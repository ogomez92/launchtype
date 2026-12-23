//! Task manager mode (`<`) — the UI half of [`launchtype_services::tasks`].
//!
//! Enter on a task ends every instance of it, on a background thread: a
//! program can take a moment to go, and an administrator prompt stays up for
//! as long as the user leaves it. The outcome is announced, and the list is
//! read again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use launchtype_core::i18n::{format_args, tr, Arg};
use launchtype_core::mode::UiMode;
use launchtype_core::tasks::{display_name, Process};
use launchtype_services::sounds::SoundPlayer;
use launchtype_services::tasks::{end, scan, EndError};
use wxdragon::WxWidget;

use crate::shell::{update_list, with_shell, SharedShell};
use crate::speech::speak_now;

/// A task is being ended. Not in the shell, which a modal dialog may have
/// borrowed by the time the outcome comes back.
static ENDING: AtomicBool = AtomicBool::new(false);

/// Enter on the task whose program is called `name`.
pub fn end_task(shell: &SharedShell, name: &str) {
    let sounds = {
        let s = shell.borrow();
        // The first row is selected without anyone having chosen it, and
        // nothing has read it out yet. Everywhere else Enter there is
        // harmless; here it would close a program with work in it.
        if s.edit.has_focus() && s.edit.get_value().is_empty() {
            s.sounds.play("error");
            speak_now(&tr("Type the name of a task or arrow to it first"), true);
            return;
        }
        s.sounds.clone()
    };
    if ENDING.swap(true, Ordering::Relaxed) {
        speak_now(&tr("Still ending the last task"), true);
        return;
    }
    sounds.play("run");
    speak_now(
        &format_args(&tr("Ending {name}"), &[("name", Arg::Str(display_name(name)))]),
        true,
    );
    let name = name.to_string();
    std::thread::spawn(move || {
        let result = end(&name);
        let processes = scan();
        wxdragon::call_after(Box::new(move || finish(&sounds, &name, result, &processes)));
    });
}

/// Announce how it went wherever the user is now, since they asked for it,
/// and show what is still running if they are still looking at the list.
fn finish(
    sounds: &Arc<SoundPlayer>,
    name: &str,
    result: Result<usize, EndError>,
    processes: &[Process],
) {
    ENDING.store(false, Ordering::Relaxed);
    with_shell(|shell| {
        let showing = {
            // Already borrowed means a modal dialog is up. The list is read
            // again on the next visit anyway.
            let Ok(mut s) = shell.try_borrow_mut() else { return };
            s.controller.set_tasks(processes);
            s.mode == UiMode::Tasks && s.frame.is_shown()
        };
        if showing {
            // Back to the empty field, whatever the outcome. The selection
            // goes to the first row when the list is redrawn, so with the
            // focus left there a second Enter would end that one.
            let edit = shell.borrow().edit;
            edit.change_value("");
            edit.set_focus();
            update_list(shell);
        }
    });
    sounds.play(if result.is_ok() { "match" } else { "error" });
    speak_now(&outcome(name, &result), true);
}

fn outcome(name: &str, result: &Result<usize, EndError>) -> String {
    let (message, count) = match result {
        Ok(1) => (tr("{name} ended"), 1),
        Ok(count) => (tr("{name} ended, {count} instances"), *count),
        Err(EndError::NotRunning) => (tr("{name} was no longer running"), 0),
        Err(EndError::AdminDeclined) => {
            (tr("{name} was not ended, it needs administrator rights"), 0)
        }
        Err(EndError::StillRunning) => (tr("Could not end {name}"), 0),
    };
    format_args(
        &message,
        &[("name", Arg::Str(display_name(name))), ("count", Arg::Int(count as i64))],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outcome_names_the_task_and_counts_its_instances() {
        assert_eq!(outcome("chrome.exe", &Ok(1)), "chrome ended");
        assert_eq!(outcome("chrome.exe", &Ok(12)), "chrome ended, 12 instances");
        assert_eq!(
            outcome("chrome.exe", &Err(EndError::NotRunning)),
            "chrome was no longer running"
        );
        assert_eq!(
            outcome("chrome.exe", &Err(EndError::AdminDeclined)),
            "chrome was not ended, it needs administrator rights"
        );
        assert_eq!(outcome("Safari", &Err(EndError::StillRunning)), "Could not end Safari");
    }
}
