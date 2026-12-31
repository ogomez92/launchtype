//! Applications mode (`@`) — keeping its list current without making anyone
//! wait for it (see [`launchtype_services::apps_cache`]).

use launchtype_core::mode::UiMode;
use wxdragon::WxWidget;

use crate::controller::{Item, ModeController};
use crate::shell::{update_list, with_shell, SharedShell};

/// Look for programs installed or removed since the last look, in the
/// background. Run at startup, so the first visit finds a list waiting, and on
/// every visit after that.
pub fn refresh(controller: &ModeController) {
    controller.apps.refresh(|| wxdragon::call_after(Box::new(|| with_shell(redraw))));
}

/// The list has changed: show it, if the rows on screen are now wrong.
///
/// Not while the list has the keyboard, for the same reason as timer mode's
/// times: the rows would move under the screen reader. The ones on screen still
/// launch what they say, and the next keystroke or visit brings the new list.
fn redraw(shell: &SharedShell) {
    let outdated = {
        // Already borrowed means a modal dialog is up.
        let Ok(s) = shell.try_borrow_mut() else { return };
        if s.mode != UiMode::Apps || !s.frame.is_shown() || s.list.has_focus() {
            return;
        }
        // A search that finds the same as before is left alone, because
        // redrawing it would read the first result out again.
        let (current, _) = s.controller.matching_apps(&s.edit.get_value().to_lowercase());
        !same_rows(&s.items, &current)
    };
    if outdated {
        update_list(shell);
    }
}

fn same_rows(shown: &[Item], current: &[Item]) -> bool {
    shown.len() == current.len()
        && shown.iter().zip(current).all(|(a, b)| a.id == b.id && a.name == b.name)
}
