//! Modal dialogs — ports of the `src/ui/*.py` dialogs. Nested modals are
//! avoided structurally: OK handlers only validate and end the modal; any
//! follow-up dialog (the "Edit Assistant" question) opens after `show_modal`
//! returns, which sidesteps the Windows default-button double-click bug the
//! Python code worked around with wx.CallAfter.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use launchtype_core::alarms::AlarmDef;
use launchtype_core::bitwarden::ImportPlan;
use launchtype_core::i18n::{format_args, tr, Arg};
use launchtype_core::merge;
use launchtype_core::mode::UiMode;
use launchtype_core::model::Command;
use launchtype_core::portable::{self, Target, VarSpec};
use launchtype_core::query;
use launchtype_core::snippet_vars;
use launchtype_core::timers::{TickUnit, TimerDef, TimerKind};
use launchtype_core::totp::{Totp, TotpError};
use launchtype_core::vault::EntryKind;
use launchtype_services::sounds::{SoundPlayer, ALARM_SOUNDS, STOPWATCH_SOUNDS, TIMER_SOUNDS};
use wxdragon::dialogs::dir_dialog::DirDialog;
use wxdragon::dialogs::file_dialog::{FileDialog, FileDialogStyle};
use wxdragon::dialogs::message_dialog::{MessageDialog, MessageDialogStyle};
use wxdragon::dialogs::Dialog;
use wxdragon::prelude::*;

use crate::controller::ModeController;

const ID_OK: i32 = wxdragon::id::ID_OK;
const ID_YES: i32 = wxdragon::id::ID_YES;

/// How far apart the insert-variable menus' id ranges sit.
///
/// Every menu on a dialog posts `wxEVT_MENU` to that same dialog, so each
/// field needs a range wide enough that a pick can only ever land in the field
/// it was opened from. A menu is the catalog (~24) plus however many
/// placeholders the user has defined, which has no fixed ceiling — 500 is far
/// past what anyone will write by hand.
const VARIABLE_MENU_STRIDE: i32 = 500;

/// First menu id of each insert-variable menu; a line takes
/// `base + its index in [`variable_choices`]`.
const PATH_VARIABLE_MENU_BASE_ID: i32 = 6300;
const ARGS_VARIABLE_MENU_BASE_ID: i32 = PATH_VARIABLE_MENU_BASE_ID + VARIABLE_MENU_STRIDE;
const SNIPPET_VARIABLE_MENU_BASE_ID: i32 = ARGS_VARIABLE_MENU_BASE_ID + VARIABLE_MENU_STRIDE;
const VARIABLE_VARIABLE_MENU_BASE_ID: i32 = SNIPPET_VARIABLE_MENU_BASE_ID + VARIABLE_MENU_STRIDE;


/// Model ids offered in the AI-model dropdown, in display order.
const AI_MODEL_IDS: [&str; 3] = ["claude-opus-4-8", "claude-sonnet-5", "claude-haiku-4-5"];

/// Language codes offered in the language dropdown, in display order.
/// `"system"` follows the OS locale; the rest name a shipped catalog.
const LANGUAGE_CODES: [&str; 3] = [launchtype_core::settings::LANGUAGE_SYSTEM, "en", "es"];

/// `date_format` values, in the order the Settings choice lists them.
const DATE_FORMATS: [&str; 2] =
    [launchtype_core::settings::DATE_FORMAT_US, launchtype_core::settings::DATE_FORMAT_EU];

/// Exposes `label` as the accessible name of a control that would otherwise
/// announce only its type.
///
/// wxWidgets is compiled with `wxUSE_ACCESSIBILITY`, so its generic
/// `wxWindowAccessible::GetName` shadows native controls. Only `wxButton` reads
/// its `GetLabel()`; every other control falls through to `wxWindow::GetName()`,
/// the internal control name — `"check"`, `"text"`, `"choice"`, `"spinctrl"` —
/// and that non-empty bogus name also suppresses the screen reader's fallback to
/// the adjacent `StaticText`. Setting the window name to the (mnemonic-stripped)
/// label is what makes assistive tech announce the control. Buttons don't need
/// this; static-text labels stay as-is.
fn ax_name<W: WxWidget>(ctrl: &W, label: &str) {
    ctrl.set_name(&strip_mnemonics(label));
}

/// Builds a checkbox with its accessible name wired up. See [`ax_name`].
fn checkbox(parent: &dyn WxWidget, label: &str) -> CheckBox {
    let cb = CheckBox::builder(parent).with_label(label).build();
    ax_name(&cb, label);
    cb
}

/// Strips wx mnemonic markers so the accessible name reads naturally: a lone `&`
/// marks the shortcut key and is dropped, while `&&` is a literal ampersand.
fn strip_mnemonics(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn error_box(parent: &Dialog, text: &str, title: &str) {
    MessageDialog::builder(parent, text, title)
        .with_style(MessageDialogStyle::OK | MessageDialogStyle::IconError)
        .build()
        .show_modal();
}

fn question_box(parent: &Frame, text: &str, title: &str) -> bool {
    let result = MessageDialog::builder(parent, text, title)
        .with_style(MessageDialogStyle::YesNo | MessageDialogStyle::IconQuestion)
        .build()
        .show_modal();
    result == ID_YES
}

fn labeled_row(dialog: &Dialog, sizer: &BoxSizer, label: &str) -> TextCtrl {
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    let text_label = StaticText::builder(dialog).with_label(label).build();
    let entry = TextCtrl::builder(dialog).build();
    ax_name(&entry, label);
    row.add(&text_label, 0, SizerFlag::All, 0);
    row.add(&entry, 0, SizerFlag::All, 0);
    sizer.add_sizer(&row, 0, SizerFlag::All, 0);
    entry
}

/// Like [`labeled_row`], but the typed text is masked.
fn labeled_password_row(dialog: &Dialog, sizer: &BoxSizer, label: &str) -> TextCtrl {
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    let text_label = StaticText::builder(dialog).with_label(label).build();
    let entry = TextCtrl::builder(dialog)
        .with_style(wxdragon::widgets::textctrl::TextCtrlStyle::Password)
        .build();
    ax_name(&entry, label);
    row.add(&text_label, 0, SizerFlag::All, 0);
    row.add(&entry, 0, SizerFlag::All, 0);
    sizer.add_sizer(&row, 0, SizerFlag::All, 0);
    entry
}

/// Insert `text` where the caret is and leave focus in the field, so typing
/// carries straight on after picking a variable.
fn insert_at_caret(entry: &TextCtrl, text: &str) {
    let value = entry.get_value();
    // wx counts characters, not bytes; a path may hold non-ASCII.
    let chars: Vec<char> = value.chars().collect();
    let at = (entry.get_insertion_point().max(0) as usize).min(chars.len());
    let mut updated: String = chars[..at].iter().collect();
    updated.push_str(text);
    updated.extend(chars[at..].iter());
    entry.set_value(&updated);
    entry.set_insertion_point((at + text.chars().count()) as i64);
    entry.set_focus();
}

/// A placeholder as it is written *in a menu line*: `portable::placeholder`
/// with an `&` before the name.
///
/// Without an explicit `&` somewhere in the label, Windows falls back to the
/// item's leading character as its implicit access key, and every one of these
/// items starts with `{{`, so a screen reader announced that brace as the
/// shortcut on every single row. This only changes what native Win32 reports
/// as the item's shortcut; what gets inserted into the field is
/// `VariableChoice::placeholder`, the real unmarked text.
///
/// Every menu line has to go through here. The one that did not — the user's
/// own variables, which built their label by hand — kept announcing the brace
/// long after the rest were fixed.
fn menu_placeholder(name: &str) -> String {
    format!("{}&{}{}", portable::OPEN, name, portable::CLOSE)
}

/// The menu line for one placeholder: what to type, what it means, and what it
/// resolves to here — the resolved value is the part that tells the user
/// whether the variable is the one they want.
fn variable_menu_label(spec: &VarSpec, vars: &portable::Vars) -> String {
    let name = menu_placeholder(spec.name);
    let description = portable::description(spec.name);
    match vars.display_value(spec.name) {
        Some(value) => format!("{name} - {} ({})", description, one_line(&value, MENU_TEXT_LIMIT)),
        // A default-handler variable has no path to show.
        None => format!("{name} - {description}"),
    }
}

/// One line of an insert-variable menu: what it says, and what it drops into
/// the field.
///
/// The built-in catalog, the clock placeholders and the user's own are three
/// different lookups but one menu, so they are flattened into this before the
/// menu is built — which is what keeps the `base_id + index` arithmetic below
/// to a single list.
#[derive(Clone)]
struct VariableChoice {
    placeholder: String,
    label: String,
}

impl VariableChoice {
    fn new(name: &str, label: String) -> Self {
        VariableChoice { placeholder: portable::placeholder(name), label }
    }
}

/// Which field's vocabulary a menu offers. A command's path and arguments take
/// the machine catalog; a snippet is text and takes the clock instead — a
/// snippet holding `{{programfiles}}` is nobody's idea of a signature.
#[derive(Clone, Copy, PartialEq, Eq)]
enum VariableMenu {
    Command,
    Snippet,
}

/// The lines a menu offers, in menu order: the placeholder that asks, then the
/// ones this machine answers, then the clock's, then the user's own, then the
/// way to write one.
fn variable_choices(menu: VariableMenu) -> Vec<VariableChoice> {
    let vars = launchtype_services::portable::vars();

    // `{{query}}` leads: it is the one placeholder that is *meant* to have no
    // value here, and it is the reason most people open this menu.
    let mut choices =
        vec![VariableChoice::new(query::NAME, variable_menu_label(&portable::QUERY_VAR, &vars))];

    // A snippet is text, so the machine catalog is left out of its menu: a
    // signature holding `{{programfiles}}` is nobody's idea of one. It still
    // *works* there — one vocabulary, one meaning per name — it is just not
    // what the menu is for.
    if menu == VariableMenu::Command {
        // Only placeholders this machine can resolve: offering one with no
        // value (`{{onedrive}}` without OneDrive installed) would leave the
        // literal text in the command.
        choices.extend(
            portable::all_specs()
                .into_iter()
                .filter(|spec| vars.get(spec.name).is_some())
                .map(|spec| VariableChoice::new(spec.name, variable_menu_label(&spec, &vars))),
        );
    }
    choices.extend(
        snippet_vars::CLOCK_VARS
            .iter()
            .map(|spec| VariableChoice::new(spec.name, variable_menu_label(spec, &vars))),
    );

    // The user's own, last of the resolvable ones and shown with the text they
    // stand for, clipped: a signature is several lines and a menu line is one.
    for (name, _) in launchtype_services::placeholders::current().entries() {
        let text = vars.display_value(name).unwrap_or_default();
        let label = format!("{} - {}", menu_placeholder(name), one_line(&text, MENU_TEXT_LIMIT));
        choices.push(VariableChoice::new(name, label));
    }

    choices
}

/// How much of a variable's text a menu line shows before it is clipped.
const MENU_TEXT_LIMIT: usize = 40;

/// `text` as one line of at most `limit` characters, for a label. Newlines
/// become spaces rather than being clipped at: a signature's first line is
/// usually "Best regards," which says nothing about which variable this is.
fn one_line(text: &str, limit: usize) -> String {
    let flattened: String =
        text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(limit + 1).collect();
    if flattened.chars().count() > limit {
        format!("{}...", flattened.chars().take(limit).collect::<String>().trim_end())
    } else {
        flattened
    }
}

/// Add an "insert variable" button to `row` that drops a placeholder into
/// `entry` at the caret.
///
/// The popup mirrors the Alt+M modes menu, which is the accessible pattern
/// already established in this app. `Dialog` does not implement wxdragon's
/// `MenuEvents` trait (and the orphan rule rules out adding it), but it does
/// implement `WxEvtHandler`, so the `wxEVT_MENU` the popup posts is bound
/// directly here.
fn variable_menu_button(
    dialog: &Dialog,
    row: &BoxSizer,
    entry: &TextCtrl,
    label: &str,
    base_id: i32,
    menu: VariableMenu,
) {
    let button = Button::builder(dialog).with_label(label).build();
    row.add(&button, 0, SizerFlag::All, 0);

    // Rebuilt on every press rather than once here, because the user can add
    // to it from inside the menu itself: the list the handler below indexes
    // into has to be the list that was on screen when they picked.
    {
        let dialog = *dialog;
        button.on_click(move |_| {
            let mut builder = Menu::builder();
            for (index, choice) in variable_choices(menu).iter().enumerate() {
                builder = builder.append_item(base_id + index as i32, &choice.label, "");
            }
            let mut popup = builder.build();
            dialog.popup_menu(&mut popup, None);
        });
    }
    {
        let dialog = *dialog;
        let entry = *entry;
        dialog.bind_internal(wxdragon::event::EventType::MENU, move |event| {
            let Some(index) = event.get_id().checked_sub(base_id) else { return };
            // Ignore the other field's menu, which posts to this same dialog.
            if index >= VARIABLE_MENU_STRIDE {
                return;
            }
            if let Some(choice) = variable_choices(menu).get(index as usize) {
                insert_at_caret(&entry, &choice.placeholder);
            }
        });
    }
}

/// Add or edit one variable of the user's own — `{{hi}}` standing for whatever
/// they keep typing. `existing`: `None` = add, otherwise `(name, text)` to
/// edit. Returns true when one was saved.
///
/// Shaped like [`snippet_dialog`], because it is the same shape of thing: a
/// name, some text, and the list it came from is the `_` mode behind it.
pub fn variable_dialog(parent: &Frame, existing: Option<(String, String)>) -> bool {
    let title = if existing.is_some() { tr("Edit Variable") } else { tr("Add Variable") };
    let dialog = Dialog::builder(parent, &title).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();

    let help = tr(
        "Write {{name}} in a snippet, or in a command's path or arguments, and it is replaced by \
         the text you give it here.",
    );
    sizer.add(&StaticText::builder(&dialog).with_label(&help).build(), 0, SizerFlag::All, 0);

    let name_entry = labeled_row(&dialog, &sizer, &tr("&Name:"));
    let contents_label = tr("&Stands for:");
    sizer.add(&StaticText::builder(&dialog).with_label(&contents_label).build(), 0, SizerFlag::All, 0);
    let contents_entry = TextCtrl::builder(&dialog)
        .with_style(wxdragon::widgets::textctrl::TextCtrlStyle::MultiLine)
        .build();
    ax_name(&contents_entry, &contents_label);
    sizer.add(&contents_entry, 1, SizerFlag::Expand, 0);

    // A variable may be written out of the others, so it gets the same menu
    // the snippet dialog has.
    let variable_row = BoxSizer::builder(Orientation::Horizontal).build();
    variable_menu_button(
        &dialog,
        &variable_row,
        &contents_entry,
        &tr("Insert &variable..."),
        VARIABLE_VARIABLE_MENU_BASE_ID,
        VariableMenu::Snippet,
    );
    sizer.add_sizer(&variable_row, 0, SizerFlag::All, 0);

    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    let original_name = existing.as_ref().map(|(name, _)| name.clone());
    if let Some((name, text)) = &existing {
        name_entry.set_value(name);
        contents_entry.set_value(text);
    }

    {
        ok.on_click(move |_| {
            let name = name_entry.get_value();
            let text = contents_entry.get_value();
            if let Some(problem) =
                launchtype_core::placeholders::name_error(&name, &reserved_variable_names())
            {
                error_box(&dialog, &problem, &tr("Error"));
                return;
            }
            if text.is_empty() {
                error_box(
                    &dialog,
                    &tr("Please enter the text the variable stands for."),
                    &tr("Error"),
                );
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return false;
    }
    let name = name_entry.get_value();
    // A rename is a remove and an add: the old name would otherwise be left
    // behind, still standing for the same text.
    if let Some(original) = original_name {
        if !original.eq_ignore_ascii_case(name.trim()) {
            let _ = launchtype_services::placeholders::forget(&original);
        }
    }
    if let Err(error) = launchtype_services::placeholders::define(&name, &contents_entry.get_value())
    {
        log::warn!("variable save failed: {error}");
        crate::shell::show_error(parent, &tr("Error"), &save_failed_message(&error));
        return false;
    }
    true
}

/// Every name the app answers itself, and so cannot be taken by a variable of
/// the user's own: `{{query}}`, the clock, and this machine's catalog.
fn reserved_variable_names() -> Vec<String> {
    std::iter::once(query::NAME.to_string())
        .chain(snippet_vars::CLOCK_VARS.iter().map(|spec| spec.name.to_string()))
        .chain(portable::all_specs().into_iter().map(|spec| spec.name.to_string()))
        .collect()
}

fn save_failed_message(error: &std::io::Error) -> String {
    format_args(
        &tr("Could not save your variables: {reason}"),
        &[("reason", Arg::Str(&error.to_string()))],
    )
}

/// Rewrite a browsed-for path into placeholder form when one applies, so
/// picking a file out of your user folder does not hardcode it.
fn portabilize(path: &str) -> String {
    let vars = launchtype_services::portable::vars();
    match portable::suggest(path, &vars) {
        Some((from, to)) => portable::apply_to_setting(
            path,
            &[portable::Fix { from, to, count: 1 }],
            &vars,
        )
        .unwrap_or_else(|| path.to_string()),
        None => path.to_string(),
    }
}

fn ok_cancel_row(dialog: &Dialog, sizer: &BoxSizer) -> (Button, Button) {
    labeled_ok_cancel_row(dialog, sizer, &tr("&OK"), &tr("&Cancel"))
}

fn labeled_ok_cancel_row(
    dialog: &Dialog,
    sizer: &BoxSizer,
    ok_label: &str,
    cancel_label: &str,
) -> (Button, Button) {
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    // ID_CANCEL lets wxDialog map Escape -> Cancel; without it on a button,
    // pressing Escape does nothing. OK deliberately does NOT get ID_OK:
    // wxdragon skips every click event its handler did not consume, so the
    // click would carry on to wxDialog's own ID_OK handling and close the
    // dialog even after validation showed an error and returned. Every OK
    // handler ends the modal itself; set_default keeps Enter -> OK.
    let ok = Button::builder(dialog).with_label(ok_label).build();
    let cancel = Button::builder(dialog)
        .with_id(wxdragon::id::ID_CANCEL)
        .with_label(cancel_label)
        .build();
    ok.set_default();
    row.add(&ok, 0, SizerFlag::All, 0);
    row.add(&cancel, 0, SizerFlag::All, 0);
    sizer.add_sizer(&row, 0, SizerFlag::All, 0);
    (ok, cancel)
}

/// Show the Add/Edit/Copy command dialog and apply the result to the store.
/// `seed`: `None` = add; a command with an empty name = "add from copy";
/// otherwise edit. Returns true when a command was saved.
pub fn command_edition_dialog(
    parent: &Frame,
    controller: &mut ModeController,
    seed: Option<Command>,
) -> bool {
    let is_copying = seed.as_ref().is_some_and(|c| c.name.is_empty());
    let is_editing = seed.is_some() && !is_copying;
    let title = if is_editing {
        tr("Edit Command")
    } else if is_copying {
        tr("Add command from copy")
    } else {
        tr("Add Command")
    };

    let dialog = Dialog::builder(parent, &title).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let help = StaticText::builder(&dialog)
        .with_label(&tr("Enter the information about the command you wish to add:"))
        .build();
    sizer.add(&help, 0, SizerFlag::All, 0);

    let path_row = BoxSizer::builder(Orientation::Horizontal).build();
    let path_label = StaticText::builder(&dialog).with_label(&tr("&Path to file:")).build();
    let path_entry = TextCtrl::builder(&dialog).build();
    ax_name(&path_entry, &tr("&Path to file:"));
    let browse = Button::builder(&dialog).with_label(&tr("&Browse...")).build();
    path_row.add(&path_label, 0, SizerFlag::All, 0);
    path_row.add(&path_entry, 0, SizerFlag::All, 0);
    path_row.add(&browse, 0, SizerFlag::All, 0);
    variable_menu_button(
        &dialog,
        &path_row,
        &path_entry,
        // Distinct labels, not two buttons both reading "Variable": a screen
        // reader announces the label, and "which one am I on" must be obvious.
        &tr("Path &variable..."),
        PATH_VARIABLE_MENU_BASE_ID,
        VariableMenu::Command,
    );
    sizer.add_sizer(&path_row, 0, SizerFlag::All, 0);

    let args_row = BoxSizer::builder(Orientation::Horizontal).build();
    let args_title = tr("&Arguments (optional, comma separated):");
    let args_label = StaticText::builder(&dialog).with_label(&args_title).build();
    let args_entry = TextCtrl::builder(&dialog).build();
    ax_name(&args_entry, &args_title);
    args_row.add(&args_label, 0, SizerFlag::All, 0);
    args_row.add(&args_entry, 0, SizerFlag::All, 0);
    variable_menu_button(
        &dialog,
        &args_row,
        &args_entry,
        &tr("Argument var&iable..."),
        ARGS_VARIABLE_MENU_BASE_ID,
        VariableMenu::Command,
    );
    sizer.add_sizer(&args_row, 0, SizerFlag::All, 0);

    let name_entry = labeled_row(&dialog, &sizer, &tr("Display &Name:"));
    let shortcut_entry = labeled_row(&dialog, &sizer, &tr("&Shortcut (optional):"));
    let admin_checkbox = checkbox(&dialog, &tr("Run as ad&ministrator"));
    sizer.add(&admin_checkbox, 0, SizerFlag::All, 0);
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    if let Some(command) = &seed {
        path_entry.set_value(&command.path);
        args_entry.set_value(command.args());
        name_entry.set_value(&command.name);
        shortcut_entry.set_value(command.shortcut());
        admin_checkbox.set_value(command.run_as_admin());
    }

    {
        browse.on_click(move |_| {
            let file_dialog = FileDialog::builder(&dialog)
                .with_message(&tr("Choose a file"))
                .with_default_dir(&std::env::current_dir().unwrap_or_default().to_string_lossy())
                .with_wildcard("*.*")
                .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist)
                .build();
            if file_dialog.show_modal() == ID_OK {
                if let Some(path) = file_dialog.get_path() {
                    // Store the portable form: browsing to something in your
                    // user folder must not hardcode that folder.
                    path_entry.set_value(&portabilize(&path));
                }
            }
        });
    }
    {
        // Validation errors stay inside the modal (matching Python); success
        // ends the modal and the save happens after show_modal returns.
        // A shortcut may belong to at most one command. When editing, the
        // command's own shortcut must not clash with itself; adds and copies
        // exclude nothing (the original still owns its shortcut).
        let editing_id = if is_editing {
            seed.as_ref().map(|c| c.id.clone())
        } else {
            None
        };
        let existing_shortcuts: Vec<String> = controller
            .commands
            .file
            .commands
            .iter()
            .filter(|c| editing_id.as_deref() != Some(c.id.as_str()))
            .map(|c| c.shortcut().to_string())
            .collect();
        ok.on_click(move |_| {
            let path = path_entry.get_value();
            let vars = launchtype_services::portable::vars();
            // A typo inside {{...}} would otherwise be launched literally.
            let unknown = portable::unknown_placeholders(&path, &vars);
            if let Some(name) = unknown.first() {
                error_box(
                    &dialog,
                    &format_args(
                        &tr("There is no variable called {name}. Use the Variable button to pick one."),
                        &[("name", Arg::Str(&portable::placeholder(name)))],
                    ),
                    &tr("Unknown variable"),
                );
                return;
            }
            // {{browser}} names a handler rather than a file, so there is
            // nothing on disk to check — and neither is there when part of the
            // path is only typed in as the command launches.
            if query::count(&path, "") == 0 {
                if let Target::Path(resolved) = portable::resolve_target(&path, &vars) {
                    if !std::path::Path::new(&resolved).exists() {
                        error_box(&dialog, &tr("This path is incorrect."), "Error");
                        return;
                    }
                }
            }
            if name_entry.get_value().is_empty() {
                error_box(
                    &dialog,
                    &tr("The command must have a display name."),
                    &tr("No display name provided"),
                );
                return;
            }
            let shortcut = shortcut_entry.get_value().to_lowercase();
            if !shortcut.is_empty() && existing_shortcuts.contains(&shortcut) {
                error_box(&dialog, &tr("The shortcut is already in use."), &tr("Shortcut taken"));
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return false;
    }

    // Editing rebuilds the command from scratch (delete + re-add), carrying
    // its usage count across so stats mode doesn't reset on every edit.
    let mut preserved_run_count = 0;
    if is_editing {
        let old = seed.as_ref().unwrap();
        preserved_run_count = old.run_count();
        controller.commands.pop_by_uuid(&old.id);

        let new_path = path_entry.get_value();
        if old.path != new_path {
            let same_path: Vec<String> = controller
                .commands
                .file
                .commands
                .iter()
                .filter(|c| c.path == old.path)
                .map(|c| c.name.clone())
                .collect();
            if !same_path.is_empty() {
                let mut names = String::new();
                for name in same_path.iter().take(5) {
                    names.push_str(name);
                    names.push_str(", ");
                }
                if same_path.len() > 5 {
                    names.push_str(&tr("and "));
                    names.push_str(&(same_path.len() - 5).to_string());
                    names.push_str(&tr(" more. "));
                }
                let text = format!(
                    "{}{}{}",
                    tr("This path is already in use by the following actions: "),
                    names,
                    tr("Do you want to change the path for all of them?")
                );
                if question_box(parent, &text, &tr("Edit Assistant")) {
                    let old_path = old.path.clone();
                    for command in &mut controller.commands.file.commands {
                        if command.path == old_path {
                            command.path = new_path.clone();
                        }
                    }
                    controller.commands.sync();
                }
            }
        }
    }

    controller.commands.add_command(
        &path_entry.get_value(),
        &name_entry.get_value(),
        &args_entry.get_value(),
        &shortcut_entry.get_value(),
        admin_checkbox.get_value(),
        preserved_run_count,
    );
    true
}

/// What the user chose in the portability dialog.
pub enum PortabilityChoice {
    /// Apply these fixes (a subset of the ones offered).
    Fix(Vec<portable::Fix>),
    /// Leave everything alone this time, but ask again next start.
    NotNow,
    /// Leave everything alone and stop checking.
    NeverAsk,
}

/// Offer to replace machine-specific paths with placeholders.
///
/// Fixes are listed one row per *rule*, not per command: the real file has 389
/// commands but only about a dozen distinct rules, and a 389-row list would be
/// unusable with a screen reader.
pub fn portability_dialog(
    parent: &Frame,
    report: &portable::Report,
) -> PortabilityChoice {
    let dialog = Dialog::builder(parent, &tr("Machine-specific paths")).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();

    let help = StaticText::builder(&dialog)
        .with_label(&tr(
            "Some commands point at folders and programs that only exist on this machine, so they will break if you move Launchtype elsewhere. Tick the ones to replace with a variable that each machine resolves for itself.",
        ))
        .build();
    sizer.add(&help, 0, SizerFlag::All, 5);

    let list_title = tr("&Replacements to make:");
    let list_label = StaticText::builder(&dialog).with_label(&list_title).build();
    sizer.add(&list_label, 0, SizerFlag::All, 5);
    let list = CheckListBox::builder(&dialog).build();
    ax_name(&list, &list_title);
    for fix in &report.fixes {
        list.append(&format_args(
            &tr("{from} becomes {to} ({count} used)"),
            &[
                ("from", Arg::Str(&fix.from)),
                ("to", Arg::Str(&fix.to)),
                ("count", Arg::Int(fix.count as i64)),
            ],
        ));
    }
    // Everything on offer is safe and reversible from the Edit dialog, so
    // start with all of it ticked: the common answer is "yes, all of them".
    for index in 0..list.get_count() {
        list.check(index, true);
    }
    sizer.add(&list, 1, SizerFlag::Expand, 5);

    let button_row = BoxSizer::builder(Orientation::Horizontal).build();
    let fix = Button::builder(&dialog).with_id(ID_OK).with_label(&tr("&Fix selected")).build();
    let not_now = Button::builder(&dialog)
        .with_id(wxdragon::id::ID_CANCEL)
        .with_label(&tr("&Not now"))
        .build();
    let never = Button::builder(&dialog).with_label(&tr("Ne&ver ask again")).build();
    fix.set_default();
    for button in [&fix, &not_now, &never] {
        button_row.add(button, 0, SizerFlag::All, 0);
    }
    sizer.add_sizer(&button_row, 0, SizerFlag::All, 5);
    dialog.set_sizer_and_fit(sizer, true);

    const ID_NEVER: i32 = 6500;
    {
        fix.on_click(move |_| dialog.end_modal(ID_OK));
    }
    {
        not_now.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }
    {
        never.on_click(move |_| dialog.end_modal(ID_NEVER));
    }

    match dialog.show_modal() {
        ID_OK => PortabilityChoice::Fix(
            report
                .fixes
                .iter()
                .enumerate()
                .filter(|(index, _)| list.is_checked(*index as u32))
                .map(|(_, fix)| fix.clone())
                .collect(),
        ),
        ID_NEVER => PortabilityChoice::NeverAsk,
        _ => PortabilityChoice::NotNow,
    }
}

/// One line of the merge list: what the command is, plus whatever the checks
/// turned up about it. Everything goes on the row itself rather than into a
/// details pane, because a screen reader reads the row and nothing else.
fn merge_row_label(candidate: &merge::Candidate) -> String {
    let mut label = format_args(
        &tr("{name} ({path})"),
        &[
            ("name", Arg::Str(&candidate.command.name)),
            ("path", Arg::Str(&candidate.command.path)),
        ],
    );
    for warning in &candidate.warnings {
        label.push_str(" - ");
        label.push_str(&merge_warning_text(warning));
    }
    label
}

fn merge_warning_text(warning: &merge::Warning) -> String {
    match warning {
        merge::Warning::ShortcutTaken { shortcut, owner } => format_args(
            &tr("the shortcut {shortcut} already belongs to {owner}, so this one is imported without it"),
            &[("shortcut", Arg::Str(shortcut)), ("owner", Arg::Str(owner))],
        ),
        merge::Warning::ShortcutTakenInFile { shortcut, owner } => format_args(
            &tr("the shortcut {shortcut} is also used by {owner} in this file, so this one is imported without it"),
            &[("shortcut", Arg::Str(shortcut)), ("owner", Arg::Str(owner))],
        ),
        merge::Warning::UnknownVariable { name } => format_args(
            &tr("there is no variable called {name} on this machine"),
            &[("name", Arg::Str(&portable::placeholder(name)))],
        ),
        merge::Warning::MissingPath { path } => format_args(
            &tr("{path} does not exist on this machine"),
            &[("path", Arg::Str(path))],
        ),
    }
}

/// Pick which of the new commands in another file to import. Returns the
/// ticked commands; empty when nothing was chosen or the dialog was cancelled.
///
/// Only commands this list does not already hold are ever offered (see
/// [`merge::plan`]), so there is no "replace" here and nothing to decide about
/// the commands already present — they are not in the list at all.
pub fn merge_dialog(parent: &Frame, file_name: &str, plan: &merge::Plan) -> Vec<Command> {
    let dialog = Dialog::builder(parent, &tr("Merge commands")).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();

    let mut summary = format_args(
        &tr("{count} new commands were found in {file}. Tick the ones to add. Nothing already in your list is changed, replaced or removed."),
        &[
            ("count", Arg::Int(plan.candidates.len() as i64)),
            ("file", Arg::Str(file_name)),
        ],
    );
    if plan.already_present > 0 {
        summary.push('\n');
        summary.push_str(&format_args(
            &tr("{count} commands in that file are already in your list and are not shown."),
            &[("count", Arg::Int(plan.already_present as i64))],
        ));
    }
    let help = StaticText::builder(&dialog).with_label(&summary).build();
    sizer.add(&help, 0, SizerFlag::All, 5);

    let list_title = tr("Commands to &import:");
    let list_label = StaticText::builder(&dialog).with_label(&list_title).build();
    sizer.add(&list_label, 0, SizerFlag::All, 5);
    let list = CheckListBox::builder(&dialog).build();
    ax_name(&list, &list_title);
    for candidate in &plan.candidates {
        list.append(&merge_row_label(candidate));
    }
    // The user browsed to this file on purpose and only new commands are on
    // offer, so "all of them" is the expected answer; the buttons below make
    // picking a few out of a long list cheap.
    for index in 0..list.get_count() {
        list.check(index, true);
    }
    sizer.add(&list, 1, SizerFlag::Expand, 5);

    let button_row = BoxSizer::builder(Orientation::Horizontal).build();
    let all = Button::builder(&dialog).with_label(&tr("Select &all")).build();
    let none = Button::builder(&dialog).with_label(&tr("Select &none")).build();
    let import = Button::builder(&dialog)
        .with_id(ID_OK)
        .with_label(&tr("Im&port selected"))
        .build();
    let cancel = Button::builder(&dialog)
        .with_id(wxdragon::id::ID_CANCEL)
        .with_label(&tr("&Cancel"))
        .build();
    import.set_default();
    for button in [&all, &none, &import, &cancel] {
        button_row.add(button, 0, SizerFlag::All, 0);
    }
    sizer.add_sizer(&button_row, 0, SizerFlag::All, 5);
    dialog.set_sizer_and_fit(sizer, true);

    all.on_click(move |_| {
        for index in 0..list.get_count() {
            list.check(index, true);
        }
    });
    none.on_click(move |_| {
        for index in 0..list.get_count() {
            list.check(index, false);
        }
    });
    {
        import.on_click(move |_| dialog.end_modal(ID_OK));
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return Vec::new();
    }
    plan.candidates
        .iter()
        .enumerate()
        .filter(|(index, _)| list.is_checked(*index as u32))
        .map(|(_, candidate)| candidate.command.clone())
        .collect()
}

/// Settings dialog; returns true when saved (caller refreshes sound enable).
pub fn settings_dialog(
    parent: &Frame,
    settings: &mut launchtype_core::settings::SettingsStore,
) -> bool {
    let dialog = Dialog::builder(parent, &tr("Settings")).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();

    let sounds_cb = checkbox(&dialog, &tr("Ena&ble sounds"));
    sounds_cb.set_value(settings.settings.enable_sounds);
    sizer.add(&sounds_cb, 0, SizerFlag::All, 5);
    let minimized_cb = checkbox(&dialog, &tr("Start minimi&zed"));
    minimized_cb.set_value(settings.settings.start_minimized);
    sizer.add(&minimized_cb, 0, SizerFlag::All, 5);
    let snippets_cb = checkbox(&dialog, &tr("Start in s&nippets mode when invoked"));
    snippets_cb.set_value(settings.settings.snippets_on_invoke);
    sizer.add(&snippets_cb, 0, SizerFlag::All, 5);
    let portability_cb =
        checkbox(&dialog, &tr("Check commands files for machine-s&pecific paths"));
    portability_cb.set_value(settings.settings.portability_check);
    sizer.add(&portability_cb, 0, SizerFlag::All, 5);

    // How long the encrypted vault stays open, and how long a secret it copied
    // is allowed to sit on the clipboard.
    let vault_lock_title = tr("Lock the &vault after this many idle minutes (0 = after every copy):");
    let vault_lock_label = StaticText::builder(&dialog).with_label(&vault_lock_title).build();
    let vault_lock_row = BoxSizer::builder(Orientation::Horizontal).build();
    let vault_lock_spin = SpinCtrl::builder(&dialog)
        .with_min_value(0)
        .with_max_value(1440)
        .with_initial_value(settings.settings.vault_lock_minutes.min(1440) as i32)
        .build();
    ax_name(&vault_lock_spin, &vault_lock_title);
    vault_lock_row.add(&vault_lock_label, 0, SizerFlag::All, 0);
    vault_lock_row.add(&vault_lock_spin, 0, SizerFlag::All, 0);
    sizer.add_sizer(&vault_lock_row, 0, SizerFlag::All, 5);

    let vault_clip_title =
        tr("Clear the clipboard of a copied secre&t after this many seconds (0 = never):");
    let vault_clip_label = StaticText::builder(&dialog).with_label(&vault_clip_title).build();
    let vault_clip_row = BoxSizer::builder(Orientation::Horizontal).build();
    let vault_clip_spin = SpinCtrl::builder(&dialog)
        .with_min_value(0)
        .with_max_value(3600)
        .with_initial_value(settings.settings.vault_clipboard_seconds.min(3600) as i32)
        .build();
    ax_name(&vault_clip_spin, &vault_clip_title);
    vault_clip_row.add(&vault_clip_label, 0, SizerFlag::All, 0);
    vault_clip_row.add(&vault_clip_spin, 0, SizerFlag::All, 0);
    sizer.add_sizer(&vault_clip_row, 0, SizerFlag::All, 5);

    let steam_label = StaticText::builder(&dialog).with_label(&tr("Steam l&ibrary path:")).build();
    sizer.add(&steam_label, 0, SizerFlag::All, 5);
    let steam_row = BoxSizer::builder(Orientation::Horizontal).build();
    let steam_entry = TextCtrl::builder(&dialog).build();
    ax_name(&steam_entry, &tr("Steam l&ibrary path:"));
    steam_entry.set_value(&settings.settings.steam_library);
    let browse = Button::builder(&dialog).with_label(&tr("Browse...")).build();
    steam_row.add(&steam_entry, 1, SizerFlag::Expand, 5);
    steam_row.add(&browse, 0, SizerFlag::All, 0);
    sizer.add_sizer(&steam_row, 0, SizerFlag::Expand, 5);

    let ai_label = StaticText::builder(&dialog)
        .with_label(&tr("&AI model for screenshot descriptions:"))
        .build();
    sizer.add(&ai_label, 0, SizerFlag::All, 5);
    let ai_choice = Choice::builder(&dialog).build();
    ax_name(&ai_choice, &tr("&AI model for screenshot descriptions:"));
    ai_choice.append(&tr("Claude Opus (best quality)"));
    ai_choice.append(&tr("Claude Sonnet (balanced)"));
    ai_choice.append(&tr("Claude Haiku (fastest, lightest)"));
    let selected = AI_MODEL_IDS
        .iter()
        .position(|id| *id == settings.settings.ai_model)
        .unwrap_or(0);
    ai_choice.set_selection(selected as u32);
    sizer.add(&ai_choice, 0, SizerFlag::Expand, 5);

    let language_label = StaticText::builder(&dialog).with_label(&tr("&Language:")).build();
    sizer.add(&language_label, 0, SizerFlag::All, 5);
    let language_choice = Choice::builder(&dialog).build();
    ax_name(&language_choice, &tr("&Language:"));
    language_choice.append(&tr("Same as the system"));
    language_choice.append(&tr("English"));
    language_choice.append(&tr("Spanish"));
    let language_index = LANGUAGE_CODES
        .iter()
        .position(|code| *code == settings.settings.language)
        .unwrap_or(0);
    language_choice.set_selection(language_index as u32);
    sizer.add(&language_choice, 0, SizerFlag::Expand, 5);

    // How typed dates are read (Google Calendar mode). Both orders put the
    // year first; the examples are the same day, 1 October, so the difference
    // is the only thing that changes between them.
    let date_label = StaticText::builder(&dialog).with_label(&tr("Dat&e format:")).build();
    sizer.add(&date_label, 0, SizerFlag::All, 5);
    let date_choice = Choice::builder(&dialog).build();
    ax_name(&date_choice, &tr("Dat&e format:"));
    date_choice.append(&tr("Year, month, day (US): 20251001"));
    date_choice.append(&tr("Year, day, month (European): 20150110"));
    let date_index = DATE_FORMATS
        .iter()
        .position(|format| *format == settings.settings.date_format)
        .unwrap_or(0);
    date_choice.set_selection(date_index as u32);
    sizer.add(&date_choice, 0, SizerFlag::Expand, 5);

    // Every commands-shaped JSON sitting next to the app, plus whatever is
    // configured, so a missing file is still shown rather than silently lost.
    let commands_label = StaticText::builder(&dialog).with_label(&tr("Co&mmands file:")).build();
    sizer.add(&commands_label, 0, SizerFlag::All, 5);
    let commands_combo = ComboBox::builder(&dialog).build();
    ax_name(&commands_combo, &tr("Co&mmands file:"));
    let mut found = launchtype_core::model::commands_files_in(std::path::Path::new("."));
    if !found.contains(&settings.settings.commands_file) {
        found.insert(0, settings.settings.commands_file.clone());
    }
    for name in &found {
        commands_combo.append(name);
    }
    commands_combo.set_value(&settings.settings.commands_file);
    sizer.add(&commands_combo, 0, SizerFlag::Expand, 5);

    // Path mode (`/`). Both programs are external and neither is bundled, so
    // an empty box means "find it on PATH" rather than "do not use it".
    let path_label = StaticText::builder(&dialog)
        .with_label(&tr(
            "Path mode: leave these empty to look for the programs on PATH. Claude cannot listen to audio, so transcription needs Whisper.",
        ))
        .build();
    sizer.add(&path_label, 0, SizerFlag::All, 5);

    let ffmpeg_row = BoxSizer::builder(Orientation::Horizontal).build();
    let ffmpeg_static =
        StaticText::builder(&dialog).with_label(&tr("&ffmpeg program or folder:")).build();
    let ffmpeg_entry = TextCtrl::builder(&dialog).build();
    ax_name(&ffmpeg_entry, &tr("&ffmpeg program or folder:"));
    ffmpeg_entry.set_value(&settings.settings.ffmpeg_path);
    let ffmpeg_browse = Button::builder(&dialog).with_label(&tr("Browse...")).build();
    ffmpeg_row.add(&ffmpeg_static, 0, SizerFlag::All, 0);
    ffmpeg_row.add(&ffmpeg_entry, 1, SizerFlag::Expand, 0);
    ffmpeg_row.add(&ffmpeg_browse, 0, SizerFlag::All, 0);
    sizer.add_sizer(&ffmpeg_row, 0, SizerFlag::Expand, 5);

    let delete_cb =
        checkbox(&dialog, &tr("&Delete the original file after a verified conversion"));
    delete_cb.set_value(settings.settings.delete_original_after_convert);
    sizer.add(&delete_cb, 0, SizerFlag::All, 5);

    let whisper_row = BoxSizer::builder(Orientation::Horizontal).build();
    let whisper_static =
        StaticText::builder(&dialog).with_label(&tr("W&hisper transcriber:")).build();
    let whisper_entry = TextCtrl::builder(&dialog).build();
    ax_name(&whisper_entry, &tr("W&hisper transcriber:"));
    whisper_entry.set_value(&settings.settings.whisper_path);
    let whisper_browse = Button::builder(&dialog).with_label(&tr("Browse...")).build();
    whisper_row.add(&whisper_static, 0, SizerFlag::All, 0);
    whisper_row.add(&whisper_entry, 1, SizerFlag::Expand, 0);
    whisper_row.add(&whisper_browse, 0, SizerFlag::All, 0);
    sizer.add_sizer(&whisper_row, 0, SizerFlag::Expand, 5);

    let whisper_model_entry = labeled_row(
        &dialog,
        &sizer,
        &tr("Whisper model (a name, or a &ggml file for whisper.cpp):"),
    );
    whisper_model_entry.set_value(&settings.settings.whisper_model);

    let ssh_label = StaticText::builder(&dialog)
        .with_label(&tr("SSH mode: key authentication is used when a key file is set."))
        .build();
    sizer.add(&ssh_label, 0, SizerFlag::All, 5);
    let ssh_host_entry = labeled_row(&dialog, &sizer, &tr("SSH &server:"));
    ssh_host_entry.set_value(&settings.settings.ssh_host);
    let ssh_port_row = BoxSizer::builder(Orientation::Horizontal).build();
    let ssh_port_label = StaticText::builder(&dialog).with_label(&tr("SSH p&ort:")).build();
    let ssh_port_spin = SpinCtrl::builder(&dialog)
        .with_min_value(1)
        .with_max_value(65535)
        .with_initial_value(settings.settings.ssh_port as i32)
        .build();
    ax_name(&ssh_port_spin, &tr("SSH p&ort:"));
    ssh_port_row.add(&ssh_port_label, 0, SizerFlag::All, 0);
    ssh_port_row.add(&ssh_port_spin, 0, SizerFlag::All, 0);
    sizer.add_sizer(&ssh_port_row, 0, SizerFlag::All, 5);
    let ssh_user_entry = labeled_row(&dialog, &sizer, &tr("SSH &user name:"));
    ssh_user_entry.set_value(&settings.settings.ssh_user);

    let ssh_key_row = BoxSizer::builder(Orientation::Horizontal).build();
    let ssh_key_label = StaticText::builder(&dialog)
        .with_label(&tr("SSH private &key file (optional):"))
        .build();
    let ssh_key_entry = TextCtrl::builder(&dialog).build();
    ax_name(&ssh_key_entry, &tr("SSH private &key file (optional):"));
    ssh_key_entry.set_value(&settings.settings.ssh_key_path);
    let ssh_key_browse = Button::builder(&dialog).with_label(&tr("Browse...")).build();
    ssh_key_row.add(&ssh_key_label, 0, SizerFlag::All, 0);
    ssh_key_row.add(&ssh_key_entry, 1, SizerFlag::Expand, 0);
    ssh_key_row.add(&ssh_key_browse, 0, SizerFlag::All, 0);
    sizer.add_sizer(&ssh_key_row, 0, SizerFlag::Expand, 5);

    let ssh_password_entry =
        labeled_password_row(&dialog, &sizer, &tr("SSH pass&word (or key passphrase):"));
    ssh_password_entry.set_value(&settings.settings.ssh_password);

    // Realtime mode's `ca` and `11` items ask for these the first time they are
    // used; here is where a key is swapped for another one.
    let claude_api_key_entry =
        labeled_password_row(&dialog, &sizer, &tr("Claude API key (&realtime ca item):"));
    claude_api_key_entry.set_value(&settings.settings.claude_api_key);
    let elevenlabs_api_key_entry =
        labeled_password_row(&dialog, &sizer, &tr("ElevenLabs API key (realtime &11 item):"));
    elevenlabs_api_key_entry.set_value(&settings.settings.elevenlabs_api_key);

    // `;` mode asks for the key the first time too. The account is only asked
    // for there when it cannot be read off Steam, so this is where to point
    // the mode at another one.
    let steam_api_key_entry =
        labeled_password_row(&dialog, &sizer, &tr("Steam Web API ke&y (not installed games):"));
    steam_api_key_entry.set_value(&settings.settings.steam_api_key);
    let steam_account_entry = labeled_row(
        &dialog,
        &sizer,
        &tr("Steam a&ccount (empty for the one signed in to Steam):"),
    );
    steam_account_entry.set_value(&settings.settings.steam_account);

    let hint = StaticText::builder(&dialog)
        .with_label(&tr("Command line flags override these settings for the current run."))
        .build();
    sizer.add(&hint, 0, SizerFlag::All, 5);

    // There are about as many fields here as letters, so the buttons go without:
    // Enter and Escape press these two, and each Browse follows its field.
    let (ok, cancel) = labeled_ok_cancel_row(&dialog, &sizer, &tr("OK"), &tr("Cancel"));
    // Fitting matters beyond looks: at the default size everything past the
    // fold is piled onto the same spot, and VoiceOver orders controls by where
    // they sit on screen, so labels ended up nowhere near their fields.
    dialog.set_sizer_and_fit(sizer, true);

    {
        browse.on_click(move |_| {
            let dir_dialog = DirDialog::builder(
                &dialog,
                &tr("Choose Steam library folder"),
                // The stored value may be a placeholder; the picker needs the
                // real folder to start in.
                &portable::expand(
                    &steam_entry.get_value(),
                    &launchtype_services::portable::vars(),
                ),
            )
            .build();
            if dir_dialog.show_modal() == ID_OK {
                if let Some(path) = dir_dialog.get_path() {
                    steam_entry.set_value(&portabilize(&path));
                }
            }
        });
    }
    {
        ssh_key_browse.on_click(move |_| {
            let file_dialog = FileDialog::builder(&dialog)
                .with_message(&tr("Choose an SSH private key file"))
                .with_wildcard(&tr("All files (*.*)|*.*"))
                .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist)
                .build();
            if file_dialog.show_modal() == ID_OK {
                if let Some(path) = file_dialog.get_path() {
                    ssh_key_entry.set_value(&portabilize(&path));
                }
            }
        });
    }
    {
        ffmpeg_browse.on_click(move |_| {
            let file_dialog = FileDialog::builder(&dialog)
                .with_message(&tr("Choose the ffmpeg program"))
                .with_wildcard(&tr("All files (*.*)|*.*"))
                .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist)
                .build();
            if file_dialog.show_modal() == ID_OK {
                if let Some(path) = file_dialog.get_path() {
                    ffmpeg_entry.set_value(&portabilize(&path));
                }
            }
        });
    }
    {
        whisper_browse.on_click(move |_| {
            let file_dialog = FileDialog::builder(&dialog)
                .with_message(&tr("Choose the Whisper transcriber"))
                .with_wildcard(&tr("All files (*.*)|*.*"))
                .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist)
                .build();
            if file_dialog.show_modal() == ID_OK {
                if let Some(path) = file_dialog.get_path() {
                    whisper_entry.set_value(&portabilize(&path));
                }
            }
        });
    }
    {
        ok.on_click(move |_| dialog.end_modal(ID_OK));
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return false;
    }

    let language_before = settings.settings.language.clone();
    settings.settings.enable_sounds = sounds_cb.get_value();
    settings.settings.start_minimized = minimized_cb.get_value();
    settings.settings.snippets_on_invoke = snippets_cb.get_value();
    settings.settings.portability_check = portability_cb.get_value();
    settings.settings.vault_lock_minutes = vault_lock_spin.value().clamp(0, 1440) as u32;
    settings.settings.vault_clipboard_seconds = vault_clip_spin.value().clamp(0, 3600) as u32;
    settings.settings.steam_library = steam_entry.get_value();
    let ai_index = ai_choice.get_selection().unwrap_or(0) as usize;
    settings.settings.ai_model = AI_MODEL_IDS[ai_index.min(AI_MODEL_IDS.len() - 1)].to_string();
    let language_index = language_choice.get_selection().unwrap_or(0) as usize;
    settings.settings.language =
        LANGUAGE_CODES[language_index.min(LANGUAGE_CODES.len() - 1)].to_string();
    let date_index = date_choice.get_selection().unwrap_or(0) as usize;
    settings.settings.date_format =
        DATE_FORMATS[date_index.min(DATE_FORMATS.len() - 1)].to_string();
    // An empty box means "keep the current file" rather than "no commands".
    let commands_file = commands_combo.get_value().trim().to_string();
    if !commands_file.is_empty() {
        settings.settings.commands_file = commands_file;
    }
    settings.settings.ffmpeg_path = ffmpeg_entry.get_value().trim().to_string();
    settings.settings.delete_original_after_convert = delete_cb.get_value();
    settings.settings.whisper_path = whisper_entry.get_value().trim().to_string();
    settings.settings.whisper_model = whisper_model_entry.get_value().trim().to_string();
    settings.settings.ssh_host = ssh_host_entry.get_value().trim().to_string();
    settings.settings.ssh_port = ssh_port_spin.value().clamp(1, 65535) as u16;
    settings.settings.ssh_user = ssh_user_entry.get_value().trim().to_string();
    settings.settings.ssh_key_path = ssh_key_entry.get_value().trim().to_string();
    settings.settings.ssh_password = ssh_password_entry.get_value();
    settings.settings.claude_api_key = claude_api_key_entry.get_value().trim().to_string();
    settings.settings.elevenlabs_api_key =
        elevenlabs_api_key_entry.get_value().trim().to_string();
    settings.settings.steam_api_key = steam_api_key_entry.get_value().trim().to_string();
    settings.settings.steam_account = steam_account_entry.get_value().trim().to_string();
    let _ = settings.save();

    // The window and its labels were built in the old language, so a live
    // catalog swap would only half apply.
    if settings.settings.language != language_before {
        MessageDialog::builder(
            parent,
            &tr("The new language will be used the next time Launchtype starts."),
            &tr("Language changed"),
        )
        .with_style(MessageDialogStyle::OK | MessageDialogStyle::IconInformation)
        .build()
        .show_modal();
    }
    true
}

/// The sound row shared by the timer and alarm dialogs: a dropdown of the
/// tones bundled under `sounds/<category>/`, plus a "Custom file..." row backed
/// by the path entry and Browse. Each pick plays as it lands, so arrowing
/// through the dropdown auditions the tones without a separate Test button.
#[derive(Clone)]
struct SoundPicker {
    choice: Choice,
    entry: TextCtrl,
    /// Stored values, parallel to the dropdown rows after the leading
    /// "No sound"; the trailing "Custom file..." row has none, so an index
    /// past the end means "use whatever is in the entry". Shared, because the
    /// timer dialog swaps the list when its type changes.
    bundled: Rc<RefCell<Vec<String>>>,
}

impl SoundPicker {
    /// What to store on the timer or alarm: empty for the system beep, a
    /// `<category>/<file>.wav` path for a bundled tone, or the browsed-for
    /// absolute path.
    fn value(&self) -> String {
        match self.choice.get_selection() {
            None | Some(0) => String::new(),
            Some(index) => self
                .bundled
                .borrow()
                .get(index as usize - 1)
                .cloned()
                .unwrap_or_else(|| self.entry.get_value()),
        }
    }

    fn custom_index(&self) -> u32 {
        self.bundled.borrow().len() as u32 + 1
    }

    /// Audition the current pick, cutting off the one before it. Silent for
    /// "No sound" and for a custom path that is not there yet — arrowing onto
    /// either is routine, and a beep every time would only be noise.
    fn preview(&self, sounds: &SoundPlayer) {
        sounds.stop();
        let value = self.value();
        if !value.is_empty() {
            sounds.play_alert(&value);
        }
    }

    /// List the tones of `category` and select `initial` among them: a
    /// bundled tone selects its own row, anything else is a custom path.
    fn fill(&self, sounds: &SoundPlayer, category: &str, initial: &str) {
        let alerts = sounds.bundled_alerts(category);
        self.choice.clear();
        self.choice.append(&tr("No sound (system beep)"));
        for (name, _) in &alerts {
            self.choice.append(name);
        }
        self.choice.append(&tr("Custom file..."));
        *self.bundled.borrow_mut() = alerts.into_iter().map(|(_, value)| value).collect();
        let selected = match self.bundled.borrow().iter().position(|value| value == initial) {
            Some(index) => index as u32 + 1,
            None if initial.is_empty() => 0,
            None => self.custom_index(),
        };
        self.choice.set_selection(selected);
        if selected == self.custom_index() {
            self.entry.set_value(initial);
        }
    }

    /// Swap in another category's tones. A custom file carries over, since it
    /// belongs to no category; a bundled tone of the old one does not.
    fn switch_category(&self, sounds: &SoundPlayer, category: &str) {
        let custom = self.choice.get_selection() == Some(self.custom_index());
        let keep = if custom { self.entry.get_value() } else { String::new() };
        self.fill(sounds, category, &keep);
    }
}

fn sound_picker(
    dialog: &Dialog,
    sizer: &BoxSizer,
    category: &str,
    sounds: &Arc<SoundPlayer>,
    initial: &str,
) -> SoundPicker {
    let label = StaticText::builder(dialog).with_label(&tr("&Sound:")).build();
    sizer.add(&label, 0, SizerFlag::All, 0);
    let choice = Choice::builder(dialog).build();
    ax_name(&choice, &tr("&Sound:"));
    sizer.add(&choice, 0, SizerFlag::Expand, 0);

    let row = BoxSizer::builder(Orientation::Horizontal).build();
    let file_label = StaticText::builder(dialog).with_label(&tr("Custom sound &file:")).build();
    let entry = TextCtrl::builder(dialog).build();
    ax_name(&entry, &tr("Custom sound &file:"));
    let browse = Button::builder(dialog).with_label(&tr("&Browse...")).build();
    row.add(&file_label, 0, SizerFlag::All, 0);
    row.add(&entry, 0, SizerFlag::All, 0);
    row.add(&browse, 0, SizerFlag::All, 0);
    sizer.add_sizer(&row, 0, SizerFlag::All, 0);

    let picker = SoundPicker { choice, entry, bundled: Rc::new(RefCell::new(Vec::new())) };
    // An edited alert reopens on what it was saved with.
    picker.fill(sounds, category, initial);

    {
        let dialog = *dialog;
        let picker = picker.clone();
        let sounds = sounds.clone();
        browse.on_click(move |_| {
            let file_dialog = FileDialog::builder(&dialog)
                .with_message(&tr("Choose a sound file"))
                .with_wildcard(&tr("Sound files (*.wav)|*.wav|All files (*.*)|*.*"))
                .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist)
                .build();
            if file_dialog.show_modal() == ID_OK {
                if let Some(path) = file_dialog.get_path() {
                    picker.entry.set_value(&path);
                    // Browsing only means anything on the custom row, so move
                    // the dropdown there instead of dropping the pick.
                    picker.choice.set_selection(picker.custom_index());
                    // set_selection does not raise a command event, so the
                    // browsed file has to be auditioned by hand.
                    picker.preview(&sounds);
                }
            }
        });
    }
    {
        let picker = picker.clone();
        let sounds = sounds.clone();
        choice.on_selection_changed(move |_| picker.preview(&sounds));
    }

    picker
}

/// Whether the timer dialog's type dropdown is on its second row, "Stopwatch".
fn stopwatch_chosen(choice: &Choice) -> bool {
    choice.get_selection() == Some(1)
}

/// Add/edit timer dialog; writes to the store on OK. `existing` seeds the
/// fields when editing. Returns true when the store changed.
///
/// The type dropdown picks a countdown or a stopwatch. Each has fields of its
/// own; the other type's are disabled, which Tab skips, and the sound
/// dropdown lists the tones written for the chosen type.
pub fn timer_dialog(
    parent: &Frame,
    controller: &mut ModeController,
    existing: Option<TimerDef>,
) -> bool {
    let title = if existing.is_some() { tr("Edit Timer") } else { tr("Add Timer") };
    let dialog = Dialog::builder(parent, &title).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let title_entry = labeled_row(&dialog, &sizer, &tr("&Title:"));
    let desc_entry = labeled_row(&dialog, &sizer, &tr("&Description:"));

    let type_title = tr("T&ype:");
    let type_label = StaticText::builder(&dialog).with_label(&type_title).build();
    sizer.add(&type_label, 0, SizerFlag::All, 0);
    let type_choice = Choice::builder(&dialog).build();
    ax_name(&type_choice, &type_title);
    type_choice.append(&tr("Timer (counts down, then sounds once)"));
    type_choice.append(&tr("Stopwatch (sounds every so often until stopped)"));
    sizer.add(&type_choice, 0, SizerFlag::Expand, 0);

    let (minutes, repeating, every, unit) = match existing.as_ref().map(|t| &t.kind) {
        Some(TimerKind::Countdown { minutes, repeating }) => (*minutes, *repeating, 1, TickUnit::Minute),
        Some(TimerKind::Stopwatch { every, unit }) => (5, false, *every, *unit),
        None => (5, false, 1, TickUnit::Minute),
    };
    let is_stopwatch = existing.as_ref().is_some_and(TimerDef::is_stopwatch);
    type_choice.set_selection(u32::from(is_stopwatch));

    let minutes_row = BoxSizer::builder(Orientation::Horizontal).build();
    let minutes_label = StaticText::builder(&dialog).with_label(&tr("&Minutes:")).build();
    let minutes_spin = SpinCtrl::builder(&dialog)
        .with_min_value(1)
        .with_max_value(1440)
        .with_initial_value(minutes.clamp(1, 1440) as i32)
        .build();
    ax_name(&minutes_spin, &tr("&Minutes:"));
    minutes_row.add(&minutes_label, 0, SizerFlag::All, 0);
    minutes_row.add(&minutes_spin, 0, SizerFlag::All, 0);
    sizer.add_sizer(&minutes_row, 0, SizerFlag::All, 0);

    let repeating_cb = checkbox(&dialog, &tr("&Repeating (fires every X minutes until disabled)"));
    sizer.add(&repeating_cb, 0, SizerFlag::All, 0);
    repeating_cb.set_value(repeating);

    let every_row = BoxSizer::builder(Orientation::Horizontal).build();
    let every_title = tr("Sound &every:");
    let every_label = StaticText::builder(&dialog).with_label(&every_title).build();
    let every_spin = SpinCtrl::builder(&dialog)
        .with_min_value(1)
        .with_max_value(1440)
        .with_initial_value(every.clamp(1, 1440) as i32)
        .build();
    ax_name(&every_spin, &every_title);
    let unit_choice = Choice::builder(&dialog).build();
    ax_name(&unit_choice, &tr("Unit"));
    for tick_unit in TickUnit::ALL {
        unit_choice.append(&match tick_unit {
            TickUnit::Second => tr("seconds"),
            TickUnit::Minute => tr("minutes"),
            TickUnit::Hour => tr("hours"),
        });
    }
    unit_choice.set_selection(TickUnit::ALL.iter().position(|u| *u == unit).unwrap_or(1) as u32);
    every_row.add(&every_label, 0, SizerFlag::All, 0);
    every_row.add(&every_spin, 0, SizerFlag::All, 0);
    every_row.add(&unit_choice, 0, SizerFlag::All, 0);
    sizer.add_sizer(&every_row, 0, SizerFlag::All, 0);

    let category = |stopwatch: bool| if stopwatch { STOPWATCH_SOUNDS } else { TIMER_SOUNDS };
    let seeded_sound = existing.as_ref().and_then(|t| t.sound.clone()).unwrap_or_default();
    let sound =
        sound_picker(&dialog, &sizer, category(is_stopwatch), &controller.sounds, &seeded_sound);
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    let show_type = move |stopwatch: bool| {
        minutes_spin.enable(!stopwatch);
        repeating_cb.enable(!stopwatch);
        every_spin.enable(stopwatch);
        unit_choice.enable(stopwatch);
    };
    show_type(is_stopwatch);
    if let Some(seed) = &existing {
        title_entry.set_value(&seed.title);
        desc_entry.set_value(&seed.description);
    }

    {
        let sound = sound.clone();
        let sounds = controller.sounds.clone();
        type_choice.on_selection_changed(move |_| {
            let stopwatch = stopwatch_chosen(&type_choice);
            show_type(stopwatch);
            sound.switch_category(&sounds, category(stopwatch));
        });
    }
    {
        ok.on_click(move |_| {
            if title_entry.get_value().is_empty() {
                error_box(&dialog, &tr("Please enter a title for the timer."), "Error");
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    let confirmed = dialog.show_modal() == ID_OK;
    // A tone auditioned in the dropdown runs for seconds; don't let it outlive
    // the dialog it was picked in.
    controller.sounds.stop();
    if !confirmed {
        return false;
    }
    let sound = Some(sound.value());
    let kind = if stopwatch_chosen(&type_choice) {
        let unit = TickUnit::ALL
            .get(unit_choice.get_selection().unwrap_or(1) as usize)
            .copied()
            .unwrap_or(TickUnit::Minute);
        TimerKind::Stopwatch { every: every_spin.value().max(1) as u64, unit }
    } else {
        TimerKind::Countdown {
            minutes: minutes_spin.value().max(1) as u64,
            repeating: repeating_cb.get_value(),
        }
    };
    match existing {
        Some(seed) => controller.timers.update(
            TimerDef {
                title: title_entry.get_value(),
                description: desc_entry.get_value(),
                kind,
                sound,
                ..seed
            },
            controller.clock.now(),
        ),
        None => {
            controller.timers.add(
                TimerDef::new(title_entry.get_value(), desc_entry.get_value(), kind, sound),
                controller.clock.now(),
            );
            true
        }
    }
}

/// Add/edit alarm dialog; writes to the store on OK. `existing` seeds the
/// fields when editing. Returns true when the store changed.
pub fn alarm_dialog(
    parent: &Frame,
    controller: &mut ModeController,
    existing: Option<AlarmDef>,
) -> bool {
    let title = if existing.is_some() { tr("Edit Alarm") } else { tr("Add Alarm") };
    let dialog = Dialog::builder(parent, &title).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let title_entry = labeled_row(&dialog, &sizer, &tr("&Title:"));
    let desc_entry = labeled_row(&dialog, &sizer, &tr("&Description:"));

    let hour_row = BoxSizer::builder(Orientation::Horizontal).build();
    let hour_label = StaticText::builder(&dialog).with_label(&tr("&Hour (0-23):")).build();
    let hour_spin = SpinCtrl::builder(&dialog)
        .with_min_value(0)
        .with_max_value(23)
        .with_initial_value(existing.as_ref().map_or(8, |a| a.hour.min(23) as i32))
        .build();
    ax_name(&hour_spin, &tr("&Hour (0-23):"));
    hour_row.add(&hour_label, 0, SizerFlag::All, 0);
    hour_row.add(&hour_spin, 0, SizerFlag::All, 0);
    sizer.add_sizer(&hour_row, 0, SizerFlag::All, 0);

    let minute_row = BoxSizer::builder(Orientation::Horizontal).build();
    let minute_label = StaticText::builder(&dialog).with_label(&tr("&Minute (0-59):")).build();
    let minute_spin = SpinCtrl::builder(&dialog)
        .with_min_value(0)
        .with_max_value(59)
        .with_initial_value(existing.as_ref().map_or(0, |a| a.minute.min(59) as i32))
        .build();
    ax_name(&minute_spin, &tr("&Minute (0-59):"));
    minute_row.add(&minute_label, 0, SizerFlag::All, 0);
    minute_row.add(&minute_spin, 0, SizerFlag::All, 0);
    sizer.add_sizer(&minute_row, 0, SizerFlag::All, 0);

    if let Some(seed) = &existing {
        title_entry.set_value(&seed.title);
        desc_entry.set_value(&seed.description);
    }
    let seeded_sound = existing.as_ref().and_then(|a| a.sound.clone()).unwrap_or_default();
    let sound = sound_picker(&dialog, &sizer, ALARM_SOUNDS, &controller.sounds, &seeded_sound);
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    {
        ok.on_click(move |_| {
            if title_entry.get_value().is_empty() {
                error_box(&dialog, &tr("Please enter a title for the alarm."), "Error");
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    let confirmed = dialog.show_modal() == ID_OK;
    // A tone auditioned in the dropdown runs for seconds; don't let it outlive
    // the dialog it was picked in.
    controller.sounds.stop();
    if !confirmed {
        return false;
    }
    let sound = Some(sound.value());
    let hour = hour_spin.value().clamp(0, 23) as u32;
    let minute = minute_spin.value().clamp(0, 59) as u32;
    match existing {
        Some(seed) => controller.alarms.update(AlarmDef {
            title: title_entry.get_value(),
            description: desc_entry.get_value(),
            hour,
            minute,
            sound,
            ..seed
        }),
        None => {
            controller.alarms.add(AlarmDef::new(
                title_entry.get_value(),
                desc_entry.get_value(),
                hour,
                minute,
                sound,
            ));
            true
        }
    }
}

/// Give an installed app (`mode` is [`UiMode::Apps`]) or a Steam game
/// ([`UiMode::Steam`]) a shortcut, or change or clear the one it has. `id` is
/// the row's id — the app's [`launchtype_core::apps::AppTarget::as_str`] or the
/// game's appid. Returns whether anything was saved.
///
/// Apps and games come from the OS and Steam and are not the user's to rename
/// or repoint, so the shortcut is the one thing there is to edit and the
/// dialog holds nothing else. Clearing the field and pressing OK takes the
/// shortcut away.
pub fn app_shortcut_dialog(
    parent: &Frame,
    controller: &mut ModeController,
    mode: UiMode,
    name: &str,
    id: &str,
) -> bool {
    let title = format_args(&tr("Shortcut for {name}"), &[("name", Arg::Str(name))]);
    let dialog = Dialog::builder(parent, &title).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();

    let help = if mode == UiMode::Steam {
        tr(
            "Type this shortcut in Steam games mode and this game is the only result. Leave it \
             empty to remove the shortcut.",
        )
    } else {
        tr(
            "Type this shortcut in applications mode and this app is the only result. Leave it \
             empty to remove the shortcut.",
        )
    };
    sizer.add(&StaticText::builder(&dialog).with_label(&help).build(), 0, SizerFlag::All, 0);
    let shortcut_entry = labeled_row(&dialog, &sizer, &tr("&Shortcut (optional):"));
    shortcut_entry.set_value(controller.launch_shortcuts(mode).shortcuts.get(id));

    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    // Who holds what, worked out before the modal so the OK handler needs no
    // borrow of the controller.
    let taken: Vec<(String, String)> = controller
        .items_for("", mode)
        .into_iter()
        .filter(|item| !item.shortcut.is_empty() && item.id != id)
        .map(|item| (item.shortcut, item.name))
        .collect();
    let own_id = id.to_string();
    let stored = controller.launch_shortcuts(mode).shortcuts.clone();
    {
        ok.on_click(move |_| {
            let shortcut = shortcut_entry.get_value().trim().to_lowercase();
            // An app or game the last scan did not list can still hold a
            // shortcut in the file; it is named by its id then.
            let owner = taken
                .iter()
                .find(|(held, _)| *held == shortcut)
                .map(|(_, owner)| owner.clone())
                .or_else(|| stored.owner(&shortcut, &own_id).map(str::to_string));
            if let Some(owner) = owner {
                error_box(
                    &dialog,
                    &format_args(
                        &tr("The shortcut {shortcut} already belongs to {owner}."),
                        &[("shortcut", Arg::Str(&shortcut)), ("owner", Arg::Str(&owner))],
                    ),
                    &tr("Shortcut taken"),
                );
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return false;
    }
    if let Err(error) = controller.launch_shortcuts(mode).set(id, &shortcut_entry.get_value()) {
        log::warn!("shortcut save failed: {error}");
        return false;
    }
    true
}

/// Add/edit snippet dialog. `existing` = (shortcut, contents) when editing.
/// Returns true when saved (caller reloads snippets).
pub fn snippet_dialog(parent: &Frame, existing: Option<(String, String)>) -> bool {
    let title = if existing.is_some() { tr("Edit Snippet") } else { tr("Add Snippet") };
    let dialog = Dialog::builder(parent, &title).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let name_entry = labeled_row(&dialog, &sizer, &tr("Name:"));
    let contents_label = StaticText::builder(&dialog).with_label(&tr("Contents:")).build();
    sizer.add(&contents_label, 0, SizerFlag::All, 0);
    let contents_entry = TextCtrl::builder(&dialog)
        .with_style(wxdragon::widgets::textctrl::TextCtrlStyle::MultiLine)
        .build();
    ax_name(&contents_entry, &tr("Contents:"));
    sizer.add(&contents_entry, 1, SizerFlag::Expand, 0);

    // What turns a snippet into a template, said once where it is needed: the
    // rule is short enough to state, and nobody reads a manual to write a
    // signature.
    let help = tr(
        "Anything you write as {{a name}} is asked for when you copy this snippet, and the same \
         name is only asked for once. {{date}}, {{fecha}}, {{time}} and {{hora}} fill themselves \
         in, and so do the variables of your own.",
    );
    sizer.add(&StaticText::builder(&dialog).with_label(&help).build(), 0, SizerFlag::All, 0);
    let variable_row = BoxSizer::builder(Orientation::Horizontal).build();
    variable_menu_button(
        &dialog,
        &variable_row,
        &contents_entry,
        &tr("Insert &variable..."),
        SNIPPET_VARIABLE_MENU_BASE_ID,
        VariableMenu::Snippet,
    );
    sizer.add_sizer(&variable_row, 0, SizerFlag::All, 0);

    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    let original_shortcut = existing.as_ref().map(|(shortcut, _)| shortcut.clone());
    if let Some((shortcut, contents)) = &existing {
        name_entry.set_value(shortcut);
        contents_entry.set_value(contents);
    }

    {
        ok.on_click(move |_| {
            if name_entry.get_value().is_empty() || contents_entry.get_value().is_empty() {
                error_box(
                    &dialog,
                    &tr("Please enter a name and contents for the snippet."),
                    "Error",
                );
                return;
            }
            // The name *is* the file name (`snippets/<name>.txt`), so it has
            // to be one this can write without naming somewhere else.
            if !launchtype_services::snippets::is_valid_shortcut(&name_entry.get_value()) {
                error_box(
                    &dialog,
                    &tr(
                        "A snippet name is a single word, not a path: it cannot contain \\ / : * ? \" < > or |.",
                    ),
                    "Error",
                );
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return false;
    }
    let name = name_entry.get_value();
    let contents = contents_entry.get_value();
    let result = match original_shortcut {
        Some(original) => launchtype_services::snippets::update_snippet(&original, &name, &contents),
        None => launchtype_services::snippets::write_snippet(&name, &contents),
    };
    if let Err(e) = result {
        log::warn!("snippet save failed: {e}");
        error_box(&dialog, &tr("The snippet could not be saved."), "Error");
        return false;
    }
    true
}

/// Ask for the master password to open the vault. `None` when cancelled.
pub fn vault_unlock_dialog(parent: &Frame) -> Option<String> {
    let dialog = Dialog::builder(parent, &tr("Unlock the vault")).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let entry = labeled_password_row(&dialog, &sizer, &tr("&Master password:"));
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    {
        ok.on_click(move |_| {
            if entry.get_value().is_empty() {
                error_box(&dialog, &tr("Please enter your master password."), &tr("Error"));
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return None;
    }
    Some(entry.get_value())
}

/// The master password the user chose, plus the current one when they were
/// asked to prove they knew it.
pub struct VaultPasswords {
    pub current: String,
    pub new: String,
}

/// Choose a master password: for a vault that does not exist yet
/// (`changing` = false), or to replace the one it has.
///
/// The confirmation field is not ceremony here — there is no reset link and no
/// recovery, so a password typed wrong once is a vault nobody can open again.
pub fn vault_password_dialog(parent: &Frame, changing: bool) -> Option<VaultPasswords> {
    let title = if changing { tr("Change the master password") } else { tr("Set up the vault") };
    let help = if changing {
        tr("The entries themselves are not re-encrypted, so this is instant. Everything in the vault will need the new password from now on.")
    } else {
        tr("This password encrypts everything you put in the vault, and it is the only way back in: it is not stored anywhere and cannot be recovered or reset. Keep the whole vault folder together when you back it up or move Launchtype elsewhere.")
    };
    let warning = if changing {
        tr("The old password still opens old copies of the vault folder, such as backups or versions kept by a sync service. If somebody may know it, delete those copies and change the passwords stored in the vault.")
    } else {
        tr("If you already have a vault on another computer, press Cancel and wait until its whole vault folder has been copied here. A new vault set up now could replace the key of the one you have.")
    };
    let help = format!("{help}\n\n{warning}");
    let dialog = Dialog::builder(parent, &title).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let help_label = StaticText::builder(&dialog).with_label(&help).build();
    sizer.add(&help_label, 0, SizerFlag::All, 5);

    let current_entry = changing
        .then(|| labeled_password_row(&dialog, &sizer, &tr("C&urrent master password:")));
    let new_entry = labeled_password_row(&dialog, &sizer, &tr("&New master password:"));
    let confirm_entry = labeled_password_row(&dialog, &sizer, &tr("&Type it again:"));
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    {
        ok.on_click(move |_| {
            if current_entry.is_some_and(|entry| entry.get_value().is_empty()) {
                error_box(&dialog, &tr("Please enter your current master password."), &tr("Error"));
                return;
            }
            let new = new_entry.get_value();
            if new.chars().count() < launchtype_core::vault::MIN_PASSWORD_LEN {
                error_box(
                    &dialog,
                    &format_args(
                        &tr("The master password must be at least {count} characters long."),
                        &[("count", Arg::Int(launchtype_core::vault::MIN_PASSWORD_LEN as i64))],
                    ),
                    &tr("Error"),
                );
                return;
            }
            if new != confirm_entry.get_value() {
                error_box(&dialog, &tr("The two passwords do not match."), &tr("Error"));
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return None;
    }
    Some(VaultPasswords {
        current: current_entry.map(|entry| entry.get_value()).unwrap_or_default(),
        new: new_entry.get_value(),
    })
}

/// What one vault entry holds, as the dialog reads and writes it.
#[derive(Default, Clone)]
pub struct VaultEntryFields {
    pub name: String,
    pub shortcut: String,
    pub secret: String,
    pub kind: EntryKind,
}

/// The kind rows, in the order the Choice lists them. Index 0 is the default
/// so a new entry starts as a password, which is what almost all of them are.
/// The last two are only listed when adding: an existing entry cannot turn
/// into a file, and a file entry is edited in its own dialog.
const ENTRY_KINDS: [EntryKind; 4] =
    [EntryKind::Password, EntryKind::Totp, EntryKind::File, EntryKind::Folder];

/// Add or edit a vault entry. `existing` seeds the fields when editing.
///
/// The secret is shown in the clear rather than masked. A masked field is read
/// out by a screen reader as nothing at all, which would leave no way to check
/// what was typed or what is stored — and the vault is already open by the
/// time this dialog is up, so masking here would buy shoulder-surfing cover
/// and nothing else. It is multi-line so recovery codes and keys fit.
///
/// The kind decides what Enter copies later: the secret itself, or the code
/// derived from it. An authenticator seed typed in here is checked before the
/// dialog closes, because a seed that cannot produce a code is a lot easier to
/// fix now than the next time the user needs to log in somewhere.
///
/// Choosing a file or a folder disables the secret field; OK then closes the
/// dialog and the caller asks which file or folder. The name may be left
/// empty for those, and becomes the file's own.
pub fn vault_entry_dialog(parent: &Frame, existing: Option<VaultEntryFields>) -> Option<VaultEntryFields> {
    let title = if existing.is_some() { tr("Edit vault entry") } else { tr("Add to the vault") };
    let dialog = Dialog::builder(parent, &title).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let name_entry = labeled_row(&dialog, &sizer, &tr("&Name:"));
    let shortcut_entry = labeled_row(&dialog, &sizer, &tr("&Shortcut (optional):"));

    let kind_title = tr("&This entry holds:");
    let kind_label = StaticText::builder(&dialog).with_label(&kind_title).build();
    sizer.add(&kind_label, 0, SizerFlag::All, 0);
    let kind_choice = Choice::builder(&dialog).build();
    ax_name(&kind_choice, &kind_title);
    kind_choice.append(&tr("A password or other secret text"));
    kind_choice.append(&tr("An authenticator seed (Enter copies the current code)"));
    if existing.is_none() {
        kind_choice.append(&tr("A file (Enter saves a copy of it where you choose)"));
        kind_choice.append(&tr("A folder (Enter saves a copy of it where you choose)"));
    }
    kind_choice.set_selection(0);
    sizer.add(&kind_choice, 0, SizerFlag::Expand, 0);

    let secret_title = tr("Sec&ret (shown here, never written to disk unencrypted):");
    let secret_label = StaticText::builder(&dialog).with_label(&secret_title).build();
    sizer.add(&secret_label, 0, SizerFlag::All, 0);
    let secret_entry = TextCtrl::builder(&dialog)
        .with_style(wxdragon::widgets::textctrl::TextCtrlStyle::MultiLine)
        .build();
    ax_name(&secret_entry, &secret_title);
    sizer.add(&secret_entry, 1, SizerFlag::Expand, 0);
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    if let Some(seed) = &existing {
        name_entry.set_value(&seed.name);
        shortcut_entry.set_value(&seed.shortcut);
        secret_entry.set_value(&seed.secret);
        let index = ENTRY_KINDS.iter().position(|k| *k == seed.kind).unwrap_or(0);
        kind_choice.set_selection(index as u32);
    }

    {
        // A disabled field is skipped by Tab, so a screen reader user is not
        // walked through a field that would be ignored.
        kind_choice.on_selection_changed(move |_| {
            secret_entry.enable(!chosen_kind(&kind_choice).holds_file());
        });
    }
    {
        ok.on_click(move |_| {
            if chosen_kind(&kind_choice).holds_file() {
                dialog.end_modal(ID_OK);
                return;
            }
            if name_entry.get_value().trim().is_empty() || secret_entry.get_value().is_empty() {
                error_box(
                    &dialog,
                    &tr("Please enter a name and a secret for this entry."),
                    &tr("Error"),
                );
                return;
            }
            if chosen_kind(&kind_choice) == EntryKind::Totp {
                if let Err(e) = Totp::parse(&secret_entry.get_value()) {
                    error_box(&dialog, &totp_error_text(&e), &tr("Error"));
                    return;
                }
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return None;
    }
    let kind = chosen_kind(&kind_choice);
    Some(VaultEntryFields {
        name: name_entry.get_value().trim().to_string(),
        shortcut: shortcut_entry.get_value().trim().to_lowercase(),
        secret: if kind.holds_file() { String::new() } else { secret_entry.get_value() },
        kind,
    })
}

fn chosen_kind(choice: &Choice) -> EntryKind {
    let index = choice.get_selection().unwrap_or(0) as usize;
    ENTRY_KINDS.get(index).copied().unwrap_or_default()
}

/// Name a file or folder kept in the vault, when adding one (the name starts
/// out as the file's own) and when editing one. Only the name and shortcut:
/// the contents are not something a text field can show, and `note` says
/// what happens to them instead.
///
/// The returned fields' `secret` and `kind` are left at their defaults.
pub fn vault_file_entry_dialog(
    parent: &Frame,
    title: &str,
    note: &str,
    name: &str,
    shortcut: &str,
) -> Option<VaultEntryFields> {
    let dialog = Dialog::builder(parent, title).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let help = StaticText::builder(&dialog).with_label(note).build();
    sizer.add(&help, 0, SizerFlag::All, 5);
    let name_entry = labeled_row(&dialog, &sizer, &tr("&Name:"));
    let shortcut_entry = labeled_row(&dialog, &sizer, &tr("&Shortcut (optional):"));
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);
    name_entry.set_value(name);
    shortcut_entry.set_value(shortcut);

    {
        ok.on_click(move |_| {
            if name_entry.get_value().trim().is_empty() {
                error_box(&dialog, &tr("Please enter a name for this entry."), &tr("Error"));
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return None;
    }
    Some(VaultEntryFields {
        name: name_entry.get_value().trim().to_string(),
        shortcut: shortcut_entry.get_value().trim().to_lowercase(),
        ..VaultEntryFields::default()
    })
}

/// The wording for a seed the TOTP parser would not take. The error lives in
/// the core crate next to the parser; the sentences belong here with the rest
/// of the translated text.
pub fn totp_error_text(error: &TotpError) -> String {
    match error {
        TotpError::Empty => tr("There is no authenticator seed here to read."),
        TotpError::BadSecret => {
            tr("That is not a valid authenticator seed. It should be the letters and digits the site showed next to its QR code, or the whole otpauth:// link.")
        }
        TotpError::NoSecret => tr("That otpauth link does not contain a secret."),
        TotpError::BadDigits => tr("That authenticator code length is not supported; it must be 6, 7 or 8 digits."),
        TotpError::BadPeriod => tr("That authenticator time step is not supported."),
        TotpError::BadAlgorithm => tr("That authenticator hash algorithm is not supported; only SHA-1, SHA-256 and SHA-512 work."),
    }
}

/// Ask for the password a Bitwarden export was protected with when it was
/// made. Not the account's master password, unless the user chose the same
/// one — the label says which is wanted, because that is the mix-up to expect.
pub fn export_password_dialog(parent: &Frame) -> Option<String> {
    let dialog = Dialog::builder(parent, &tr("Import a Bitwarden export")).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let help = StaticText::builder(&dialog)
        .with_label(&tr("This export is password protected. Enter the password that was chosen when it was exported from Bitwarden."))
        .build();
    sizer.add(&help, 0, SizerFlag::All, 5);
    let entry = labeled_password_row(&dialog, &sizer, &tr("Export &password:"));
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    {
        ok.on_click(move |_| {
            if entry.get_value().is_empty() {
                error_box(&dialog, &tr("Please enter the export password."), &tr("Error"));
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return None;
    }
    Some(entry.get_value())
}

/// Show what the import found and ask before any of it is written.
///
/// Worth a confirmation even though the import never overwrites anything: the
/// wrong file can turn up hundreds of entries that belong to something else,
/// and finding that out before they are in the vault is much better than
/// deleting them one at a time afterwards.
pub fn confirm_bitwarden_import(parent: &Frame, plan: &ImportPlan) -> bool {
    let mut body = format_args(
        &tr("Found {passwords} passwords, {codes} authenticator codes and {others} other details, such as card numbers, notes and custom fields, to add."),
        &[
            ("passwords", Arg::Int(plan.passwords() as i64)),
            ("codes", Arg::Int(plan.codes() as i64)),
            ("others", Arg::Int(plan.others() as i64)),
        ],
    );
    if plan.already_there > 0 {
        body.push_str("\n\n");
        body.push_str(&format_args(
            &tr("{count} are already in this vault under the same name and will be left alone."),
            &[("count", Arg::Int(plan.already_there as i64))],
        ));
    }
    if plan.unsupported > 0 {
        body.push_str("\n\n");
        body.push_str(&format_args(
            &tr("{count} items are of a kind this version does not know, and will be skipped."),
            &[("count", Arg::Int(plan.unsupported as i64))],
        ));
    }
    if !plan.unreadable_codes.is_empty() {
        body.push_str("\n\n");
        body.push_str(&format_args(
            &tr("The authenticator seed could not be read for: {names}. Everything else about those items still comes across."),
            &[("names", Arg::Str(&plan.unreadable_codes.join(", ")))],
        ));
    }
    body.push_str("\n\n");
    body.push_str(&tr("Add them to the vault now?"));
    question_box(parent, &body, &tr("Import a Bitwarden export"))
}

/// Warn before setting up a vault on top of encrypted files whose key file is
/// missing. Either it is lost, and a new vault would leave them sitting there
/// unreadable, or it is still on its way from another computer, and a new
/// vault could end up replacing it — which is worth saying out loud before it
/// happens rather than after.
pub fn confirm_vault_orphans(parent: &Frame, count: usize) -> bool {
    question_box(
        parent,
        &format_args(
            &tr("The vault folder holds {count} encrypted files, but vault.meta, the key file that goes with them, is not there. If this folder is synced or copied from another computer, choose No and wait for it to finish: a new vault set up now could replace the key of the one you have. If the key file is lost for good, nothing can open those files. Set up a new, empty vault anyway?"),
            &[("count", Arg::Int(count as i64))],
        ),
        &tr("Vault key file missing"),
    )
}

/// Confirm a deletion that cannot be undone: the entry is the only copy of
/// whatever it holds, and nothing about it is recoverable once the file is gone.
pub fn confirm_vault_delete(parent: &Frame, name: &str) -> bool {
    question_box(
        parent,
        &format_args(
            &tr("Delete {name} from the vault? The secret in it cannot be recovered afterwards."),
            &[("name", Arg::Str(name))],
        ),
        &tr("Delete vault entry"),
    )
}

/// Confirm removing a program that would otherwise go without being asked
/// about (a Store app, an application bundle).
pub fn confirm_uninstall(parent: &Frame, question: &str) -> bool {
    question_box(parent, question, &tr("Uninstall"))
}

/// Ask what to crop out of the next screenshot; `None` when the user cancels.
///
/// The request used to be typed into the launcher's own input field, so the
/// same box both filtered the action list and carried the sentence sent to the
/// AI — every character typed reshuffled the list under the user. A dialog
/// keeps the two apart and gives the request a label that says what it is for.
pub fn grab_region_dialog(parent: &Frame) -> Option<String> {
    let dialog = Dialog::builder(parent, &tr("Grab a specific region")).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let help = StaticText::builder(&dialog)
        .with_label(&tr(
            "Describe the part of the screen you want cropped out, for example \"the OK button\" or \"the error message\".",
        ))
        .build();
    sizer.add(&help, 0, SizerFlag::All, 5);
    let entry = labeled_row(&dialog, &sizer, &tr("&What to grab:"));
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    {
        ok.on_click(move |_| {
            if entry.get_value().trim().is_empty() {
                error_box(&dialog, &tr("Please describe what you want to grab."), &tr("Error"));
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return None;
    }
    Some(entry.get_value().trim().to_string())
}

/// A one-line question path mode asks before sending files to Claude: what to
/// ask about them, or which language to translate them into.
///
/// The caller supplies every string, because the two uses want different
/// wording and neither is worth a dialog of its own.
pub fn path_question_dialog(
    parent: &Frame,
    title: &str,
    help: &str,
    label: &str,
) -> Option<String> {
    let dialog = Dialog::builder(parent, title).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let help_text = StaticText::builder(&dialog).with_label(help).build();
    sizer.add(&help_text, 0, SizerFlag::All, 5);
    let entry = labeled_row(&dialog, &sizer, label);
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    {
        let empty = tr("Please fill this in first.");
        ok.on_click(move |_| {
            if entry.get_value().trim().is_empty() {
                error_box(&dialog, &empty, &tr("Error"));
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return None;
    }
    Some(entry.get_value().trim().to_string())
}

/// Where a new Apps Script project is started.
const APPS_SCRIPT_NEW_PROJECT: &str = "https://script.google.com/create";

/// Walk through deploying the calendar script, and take the web app URL it
/// ends up with. `script` is already on the clipboard when this opens; the
/// button puts it back there in case something else has been copied since.
pub fn google_calendar_dialog(parent: &Frame, current_url: &str, script: &str) -> Option<String> {
    let dialog = Dialog::builder(parent, &tr("Set up Google Calendar")).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    // Read-only text rather than a label: these are steps to follow while
    // switching back and forth to the browser, so they have to be reviewable
    // line by line with the arrow keys.
    let steps = TextCtrl::builder(&dialog)
        .with_style(
            wxdragon::widgets::textctrl::TextCtrlStyle::MultiLine
                | wxdragon::widgets::textctrl::TextCtrlStyle::ReadOnly,
        )
        .with_size(Size::new(520, 200))
        .build();
    let steps_label = tr("Steps");
    ax_name(&steps, &steps_label);
    steps.set_value(&tr(
        "Launchtype reaches your calendar through a small script that runs under your own Google account, so no Google Cloud project is needed. The script has been copied to the clipboard.

1. Open Apps Script with the button below, signed in to Google. A new project opens.
2. Select everything in its editor and paste the script over it, then save.
3. Choose Deploy, New deployment, select type Web app. Execute as: Me. Who has access: Anyone. Deploy.
4. Authorize it when Google asks. Google warns that the app is not verified because it is your own script: choose Advanced, then go to the project.
5. Copy the web app URL Google shows, and paste it below.",
    ));
    sizer.add(&steps, 0, SizerFlag::All, 5);

    let button_row = BoxSizer::builder(Orientation::Horizontal).build();
    let open_button = Button::builder(&dialog).with_label(&tr("Open &Apps Script")).build();
    let copy_button = Button::builder(&dialog).with_label(&tr("Copy the &script again")).build();
    button_row.add(&open_button, 0, SizerFlag::All, 0);
    button_row.add(&copy_button, 0, SizerFlag::All, 0);
    sizer.add_sizer(&button_row, 0, SizerFlag::All, 0);

    let url_entry = labeled_row(&dialog, &sizer, &tr("Web app &URL:"));
    url_entry.set_value(current_url);
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    open_button.on_click(move |_| {
        let _ = open::that_detached(APPS_SCRIPT_NEW_PROJECT);
    });
    {
        let script = script.to_string();
        copy_button.on_click(move |_| {
            launchtype_services::clipboard::set_text(&script);
            crate::speech::speak_now(&tr("Script copied"), true);
        });
    }
    ok.on_click(move |_| {
        if !url_entry.get_value().trim().starts_with("https://script.google.com/") {
            error_box(
                &dialog,
                &tr("Paste the web app URL from Apps Script. It starts with https://script.google.com/"),
                &tr("Error"),
            );
            return;
        }
        dialog.end_modal(ID_OK);
    });
    cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));

    if dialog.show_modal() != ID_OK {
        return None;
    }
    Some(url_entry.get_value().trim().to_string())
}

/// Warn that a new event's day has already gone by, when the calendar will
/// never remind anyone of it. True to add it anyway, false to type the day
/// again — which is also what Escape and Enter do, since a past day is far
/// more often a slip than a wish.
pub fn confirm_past_event_day(parent: &Frame, day: &str) -> bool {
    let dialog = Dialog::builder(parent, &tr("That day has already passed")).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let message = StaticText::builder(&dialog)
        .with_label(&format_args(
            &tr("{day} has already passed, so Google Calendar will not remind you of this event."),
            &[("day", Arg::Str(day))],
        ))
        .build();
    sizer.add(&message, 0, SizerFlag::All, 5);

    let button_row = BoxSizer::builder(Orientation::Horizontal).build();
    let continue_button =
        Button::builder(&dialog).with_id(ID_OK).with_label(&tr("&Continue")).build();
    let reenter_button = Button::builder(&dialog)
        .with_id(wxdragon::id::ID_CANCEL)
        .with_label(&tr("&Re-enter date"))
        .build();
    reenter_button.set_default();
    button_row.add(&continue_button, 0, SizerFlag::All, 0);
    button_row.add(&reenter_button, 0, SizerFlag::All, 0);
    sizer.add_sizer(&button_row, 0, SizerFlag::All, 5);
    dialog.set_sizer_and_fit(sizer, true);
    reenter_button.set_focus();

    continue_button.on_click(move |_| dialog.end_modal(ID_OK));
    reenter_button.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));

    dialog.show_modal() == ID_OK
}

/// Where Steam hands out Web API keys.
const STEAM_API_KEY_PAGE: &str = "https://steamcommunity.com/dev/apikey";

/// Ask for the Steam Web API key `;` mode compares the library against, and,
/// when `ask_account`, for the Steam account as well: there is no reading it
/// off this machine. Returns the trimmed key and, if asked, the account.
pub fn steam_api_key_dialog(
    parent: &Frame,
    current_key: &str,
    current_account: &str,
    ask_account: bool,
) -> Option<(String, Option<String>)> {
    let dialog = Dialog::builder(parent, &tr("Steam Web API key")).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let help = StaticText::builder(&dialog)
        .with_label(&tr(
            "To list the games you own that are not installed, Launchtype asks Steam with a Steam Web API key. \
             Get one from the page the button below opens, signed in to Steam; when it asks for a domain name, \
             any will do. The key is stored locally in settings.json.",
        ))
        .build();
    sizer.add(&help, 0, SizerFlag::All, 5);
    let open_button = Button::builder(&dialog).with_label(&tr("O&pen the Steam key page")).build();
    sizer.add(&open_button, 0, SizerFlag::All, 5);
    let key_entry = labeled_password_row(&dialog, &sizer, &tr("API &key:"));
    key_entry.set_value(current_key);
    let account_entry = ask_account.then(|| {
        let entry = labeled_row(
            &dialog,
            &sizer,
            &tr("Steam &account (SteamID64, profile URL or custom URL name):"),
        );
        entry.set_value(current_account);
        entry
    });
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    open_button.on_click(move |_| {
        let _ = open::that_detached(STEAM_API_KEY_PAGE);
    });
    ok.on_click(move |_| {
        if key_entry.get_value().trim().is_empty() {
            error_box(&dialog, &tr("Please enter the API key."), &tr("Error"));
            return;
        }
        if let Some(entry) = account_entry {
            if launchtype_core::steam::parse_steam_account(&entry.get_value()).is_none() {
                error_box(&dialog, &tr("Please enter your Steam account."), &tr("Error"));
                return;
            }
        }
        dialog.end_modal(ID_OK);
    });
    cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));

    if dialog.show_modal() != ID_OK {
        return None;
    }
    Some((
        key_entry.get_value().trim().to_string(),
        account_entry.map(|entry| entry.get_value().trim().to_string()),
    ))
}

/// Ask for the API key a realtime item (`claude_api` or `elevenlabs`) reports
/// on. `None` when cancelled; the key is otherwise non-empty and trimmed.
pub fn realtime_api_key_dialog(parent: &Frame, item: &str) -> Option<String> {
    let (title, explanation) = if item == "elevenlabs" {
        (
            tr("ElevenLabs API key"),
            tr(
                "Enter an ElevenLabs API key from elevenlabs.io. It is stored locally in settings.json. \
                 If the key is restricted, it needs access to User to read your credits.",
            ),
        )
    } else {
        (
            tr("Claude API key"),
            tr(
                "Enter a Claude API key from console.anthropic.com. It is stored locally in settings.json. \
                 A regular key reports its rate limits; an Admin key reports this month's spend.",
            ),
        )
    };
    let dialog = Dialog::builder(parent, &title).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let help = StaticText::builder(&dialog).with_label(&explanation).build();
    sizer.add(&help, 0, SizerFlag::All, 5);
    let key_entry = labeled_password_row(&dialog, &sizer, &tr("API &key:"));
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    {
        ok.on_click(move |_| {
            if key_entry.get_value().trim().is_empty() {
                error_box(&dialog, &tr("Please enter the API key."), &tr("Error"));
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return None;
    }
    Some(key_entry.get_value().trim().to_string())
}

/// Prompt for Notebrook credentials; returns Some((url, token)) on OK.
pub fn notebrook_credentials_dialog(
    parent: &Frame,
    current_url: &str,
    current_token: &str,
) -> Option<(String, String)> {
    let dialog = Dialog::builder(parent, &tr("Notebrook credentials")).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let help = StaticText::builder(&dialog)
        .with_label(&tr(
            "Enter your Notebrook server URL and access token. They are stored locally in settings.json.",
        ))
        .build();
    sizer.add(&help, 0, SizerFlag::All, 5);
    let url_entry = labeled_row(&dialog, &sizer, &tr("Server &URL:"));
    url_entry.set_value(current_url);
    let token_entry = labeled_row(&dialog, &sizer, &tr("&Token:"));
    token_entry.set_value(current_token);
    let (ok, cancel) = ok_cancel_row(&dialog, &sizer);
    dialog.set_sizer_and_fit(sizer, true);

    {
        ok.on_click(move |_| {
            if url_entry.get_value().trim().is_empty() || token_entry.get_value().trim().is_empty()
            {
                error_box(
                    &dialog,
                    &tr("Please enter both the server URL and the token."),
                    &tr("Error"),
                );
                return;
            }
            dialog.end_modal(ID_OK);
        });
    }
    {
        cancel.on_click(move |_| dialog.end_modal(wxdragon::id::ID_CANCEL));
    }

    if dialog.show_modal() != ID_OK {
        return None;
    }
    Some((
        url_entry.get_value().trim().to_string(),
        token_entry.get_value().trim().to_string(),
    ))
}
