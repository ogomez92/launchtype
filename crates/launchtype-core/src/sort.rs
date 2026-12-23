//! The sort dropdown behind the results list: which modes have one, what it
//! offers there, and which setting remembers the choice.
//!
//! There is one dropdown, and it is refilled as the mode changes. Giving
//! another mode a sort order takes a [`SortOrder`], a setting to keep it in,
//! and an arm in [`SortMenu::for_mode`] and [`choose`].

use crate::i18n::tr;
use crate::mode::UiMode;
use crate::settings::Settings;
use crate::tasks::TaskSort;
use crate::uninstall::UninstallSort;

/// The orders one mode's list can be shown in.
pub trait SortOrder: Copy + Default + PartialEq + 'static {
    /// Every order, as the dropdown lists them.
    const ALL: &'static [Self];

    /// How it is kept in settings.json. Strings, so a value this version does
    /// not know falls back to the default instead of failing the whole file.
    fn key(self) -> &'static str;

    /// What the dropdown calls it.
    fn name(self) -> String;

    fn from_key(key: &str) -> Self {
        Self::ALL.iter().copied().find(|order| order.key() == key).unwrap_or_default()
    }

    /// Its position in the dropdown.
    fn index(self) -> usize {
        Self::ALL.iter().position(|order| *order == self).unwrap_or(0)
    }

    fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }
}

/// What the dropdown shows in one mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortMenu {
    /// Names what it sorts, for the label beside it and the screen reader.
    pub label: String,
    pub options: Vec<String>,
    pub selected: usize,
}

impl SortMenu {
    fn new<S: SortOrder>(label: String, current: S) -> SortMenu {
        SortMenu {
            label,
            options: S::ALL.iter().map(|order| order.name()).collect(),
            selected: current.index(),
        }
    }

    /// The dropdown for `mode`, or `None` for a mode that is not sortable.
    pub fn for_mode(mode: UiMode, settings: &Settings) -> Option<SortMenu> {
        match mode {
            // Two orders kept as a bool, the way the Python app wrote it.
            UiMode::Commands => Some(SortMenu {
                label: tr("Sort commands by:"),
                options: vec![tr("Last modified"), tr("Number of uses")],
                selected: settings.command_sort_by_uses as usize,
            }),
            UiMode::UninstallApps => Some(SortMenu::new(
                tr("Sort apps by:"),
                UninstallSort::from_key(&settings.uninstall_sort),
            )),
            UiMode::Tasks => {
                Some(SortMenu::new(tr("Sort tasks by:"), TaskSort::from_key(&settings.task_sort)))
            }
            _ => None,
        }
    }
}

/// Record that the order at `index` was picked in `mode`'s dropdown.
pub fn choose(mode: UiMode, index: usize, settings: &mut Settings) {
    match mode {
        UiMode::Commands => settings.command_sort_by_uses = index == 1,
        UiMode::UninstallApps => {
            settings.uninstall_sort = UninstallSort::from_index(index).key().to_string()
        }
        UiMode::Tasks => settings.task_sort = TaskSort::from_index(index).key().to_string(),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sortable_modes() -> Vec<UiMode> {
        let settings = Settings::default();
        UiMode::MENU_MODES
            .into_iter()
            .filter(|mode| SortMenu::for_mode(*mode, &settings).is_some())
            .collect()
    }

    #[test]
    fn only_these_modes_have_a_dropdown() {
        assert_eq!(sortable_modes(), [UiMode::Commands, UiMode::UninstallApps, UiMode::Tasks]);
    }

    #[test]
    fn the_dropdown_offers_what_the_mode_sorts_by() {
        let settings = Settings::default();
        let commands = SortMenu::for_mode(UiMode::Commands, &settings).unwrap();
        assert_eq!(commands.label, "Sort commands by:");
        assert_eq!(commands.options, ["Last modified", "Number of uses"]);
        assert_eq!(commands.selected, 0);

        let apps = SortMenu::for_mode(UiMode::UninstallApps, &settings).unwrap();
        assert_eq!(apps.label, "Sort apps by:");
        assert_eq!(
            apps.options,
            ["Size, largest first", "Name", "Install date, newest first", "Publisher"]
        );
        assert_eq!(apps.selected, 0);

        let tasks = SortMenu::for_mode(UiMode::Tasks, &settings).unwrap();
        assert_eq!(tasks.label, "Sort tasks by:");
        assert_eq!(
            tasks.options,
            ["Memory, most first", "CPU, most first", "Name", "Instances, most first"]
        );
        assert_eq!(tasks.selected, 0);
    }

    /// Whatever is picked is what the dropdown shows the next time, in every
    /// mode that has one: this is what catches a mode added to `for_mode` and
    /// forgotten in `choose`.
    #[test]
    fn a_choice_is_remembered() {
        for mode in sortable_modes() {
            let mut settings = Settings::default();
            let count = SortMenu::for_mode(mode, &settings).unwrap().options.len();
            for index in (0..count).rev() {
                choose(mode, index, &mut settings);
                let menu = SortMenu::for_mode(mode, &settings).unwrap();
                assert_eq!(menu.selected, index, "{mode:?}");
            }
        }
    }

    #[test]
    fn choosing_in_one_mode_leaves_the_others_alone() {
        for mode in sortable_modes() {
            let mut settings = Settings::default();
            choose(mode, 1, &mut settings);
            for other in sortable_modes().into_iter().filter(|other| *other != mode) {
                assert_eq!(SortMenu::for_mode(other, &settings).unwrap().selected, 0);
            }
        }
    }

    #[test]
    fn choosing_where_there_is_no_dropdown_changes_nothing() {
        let mut settings = Settings::default();
        choose(UiMode::Snippets, 1, &mut settings);
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn a_setting_from_another_version_falls_back_to_the_first_order() {
        let settings = Settings { uninstall_sort: "colour".into(), ..Default::default() };
        assert_eq!(SortMenu::for_mode(UiMode::UninstallApps, &settings).unwrap().selected, 0);
    }
}
