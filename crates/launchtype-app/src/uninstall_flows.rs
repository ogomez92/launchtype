//! Uninstall apps mode (`(`) — the UI half of
//! [`launchtype_services::uninstall`].
//!
//! Nothing is read at startup. Entering the mode loads the installed programs
//! on a background thread (measuring the folders of the ones that never
//! recorded their size takes a second or so), and the list says so meanwhile.
//! The list is kept for later visits until an uninstall has run.

use launchtype_core::i18n::{format_args, tr, Arg};
use launchtype_core::mode::UiMode;
use launchtype_core::uninstall::UninstallTarget;
use launchtype_services::uninstall::{scan_programs, uninstall};
use wxdragon::WxWidget;

use crate::controller::UninstallState;
use crate::shell::{update_list, with_shell, with_window_up, SharedShell};
use crate::speech::speak_now;

/// Called once the switch to `(` has put the "finding" row up.
pub fn enter_mode(shell: &SharedShell) {
    load(shell);
}

/// Enter on one of the mode's action rows.
pub fn run_action(shell: &SharedShell, action: &str) {
    match action {
        "loading" => speak_now(&tr("Still finding the installed apps"), true),
        "refresh" => {
            shell.borrow_mut().controller.uninstall = UninstallState::Loading;
            update_list(shell);
            load(shell);
        }
        _ => {}
    }
}

/// Whether the user is still looking at `(` mode.
fn showing(shell: &SharedShell) -> bool {
    let s = shell.borrow();
    s.mode == UiMode::UninstallApps && s.frame.is_shown()
}

/// Read the programs on a background thread. The count is announced when
/// they land, after the mode's own announcement rather than over it —
/// unless the user has moved on, in which case they are only kept.
fn load(shell: &SharedShell) {
    shell.borrow_mut().controller.uninstall = UninstallState::Loading;
    std::thread::spawn(move || {
        let programs = scan_programs();
        wxdragon::call_after(Box::new(move || {
            with_shell(|shell| {
                let count = programs.len();
                shell.borrow_mut().controller.set_uninstall_programs(programs);
                if !showing(shell) {
                    return;
                }
                // Only redraw over an untouched list: once something has been
                // typed, the rows on screen are already searched results.
                if shell.borrow().edit.get_value().is_empty() {
                    update_list(shell);
                }
                speak_now(
                    &format_args(&tr("{count} apps installed"), &[("count", Arg::Int(count as i64))]),
                    false,
                );
            });
        }));
    });
}

/// After Enter has started an uninstaller: whatever it removes, the list
/// no longer matches the machine.
pub fn mark_stale(shell: &SharedShell) {
    shell.borrow_mut().controller.uninstall_stale = true;
}

/// Remove a program Windows or macOS would remove without asking — a Store
/// app, an application bundle — so it is asked here first. The removal runs
/// on a background thread, and its outcome is announced.
pub fn remove_after_asking(shell: &SharedShell, name: &str, target: UninstallTarget) {
    let question = match &target {
        UninstallTarget::Bundle(_) => {
            tr("Move {name} to the Trash? It can be put back from there.")
        }
        _ => tr("Uninstall {name}? Windows removes it straight away, without asking again."),
    };
    let question = format_args(&question, &[("name", Arg::Str(name))]);
    let confirmed = with_window_up(shell, |frame| {
        crate::dialogs::confirm_uninstall(frame, &question)
    });
    if !confirmed {
        return;
    }
    speak_now(&format_args(&tr("Uninstalling {name}"), &[("name", Arg::Str(name))]), true);
    shell.borrow().sounds.play("run");
    let name = name.to_string();
    std::thread::spawn(move || {
        let result = uninstall(&target);
        wxdragon::call_after(Box::new(move || {
            with_shell(|shell| {
                let message = match &result {
                    Ok(()) => format_args(&tr("{name} uninstalled"), &[("name", Arg::Str(&name))]),
                    Err(error) => format_args(
                        &tr("Could not uninstall {name}: {reason}"),
                        &[("name", Arg::Str(&name)), ("reason", Arg::Str(&error.0))],
                    ),
                };
                if result.is_ok() {
                    if let UninstallState::Loaded(programs) = &mut shell.borrow_mut().controller.uninstall {
                        programs.retain(|program| program.target != target);
                    }
                    if showing(shell) {
                        update_list(shell);
                    }
                } else {
                    shell.borrow().sounds.play("error");
                }
                speak_now(&message, true);
            });
        }));
    });
}
