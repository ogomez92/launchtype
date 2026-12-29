/// UI modes, one per data domain. A mode is entered by typing its trigger
/// character into the empty input field ('.' returns to Commands).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UiMode {
    #[default]
    Commands,
    /// The commands files next to the app, to switch to another with Enter.
    CommandsFiles,
    Snippets,
    Clipboard,
    Steam,
    /// The Steam games the account owns that are in none of this machine's
    /// Steam libraries, to install with Enter.
    SteamNotInstalled,
    /// The installed Steam games, largest first, to have Steam uninstall
    /// with Enter.
    SteamUninstall,
    /// Every application installed on this machine, as the OS itself lists
    /// them: Start Menu entries and Store apps on Windows, indexed application
    /// bundles on macOS.
    Apps,
    /// Every installed program, largest first by default, to run its
    /// uninstaller with Enter. Loaded in the background on entering the mode.
    UninstallApps,
    /// The programs running right now, most memory first by default, to end
    /// every instance of one with Enter (see [`crate::tasks`]).
    Tasks,
    /// Google Chrome's profiles, to choose the one commands open Chrome in (see
    /// [`crate::chrome`]).
    ChromeProfiles,
    Screenshots,
    Timers,
    Alarms,
    Notebrook,
    Realtime,
    Stats,
    /// Remote shell over SSH: the input field holds the command, the results
    /// list holds the output lines.
    Ssh,
    /// Pick an emoji by the name a screen reader gives it, and copy it.
    Emoji,
    /// Convert a typed number between units: feet to centimeters, Celsius to
    /// Fahrenheit, shoe sizes between countries.
    Units,
    /// Passwords and other secrets, encrypted at rest behind a master
    /// password and only ever decrypted into memory.
    Vault,
    /// The `{{name}}` variables the user has written for themselves, which
    /// snippets and commands alike expand (see [`crate::placeholders`]).
    Variables,
    /// The files and folders on the clipboard, and what can be done to them:
    /// convert, transcribe, summarize, open (see [`crate::paths`]).
    Paths,
    /// The sound devices that can record, to pick the system default from.
    AudioInputs,
    /// The sound devices that can play, to pick the system default from. Each
    /// one sounds a short tone as it is selected, so you can tell which is
    /// which before switching.
    AudioOutputs,
    /// The next month of the user's Google Calendar, and a way to add to it.
    GoogleCalendar,
    /// "Does it work?": paste a link, an email address or a local path, and
    /// find out (see [`crate::check`]).
    Check,
    /// Entered programmatically after "explore regions" analysis, not by a
    /// trigger character: lists the AI-detected regions of the last screenshot.
    Regions,
}

impl UiMode {
    /// The mode selected by typing `c` as the first character of the input
    /// field, or `None` if `c` is not a trigger character.
    pub fn from_trigger_char(c: char) -> Option<UiMode> {
        UiMode::MENU_MODES.into_iter().find(|mode| mode.trigger_char() == Some(c))
    }

    /// The trigger character that enters this mode, or `None` for modes that
    /// are only reachable programmatically (Regions). The one place triggers
    /// are listed; a mode also needs to be in [`UiMode::MENU_MODES`] to be
    /// reached by typing its own.
    pub fn trigger_char(self) -> Option<char> {
        Some(match self {
            UiMode::Snippets => '-',
            UiMode::Clipboard => '?',
            UiMode::Commands => '.',
            UiMode::CommandsFiles => '>',
            UiMode::Steam => ',',
            UiMode::SteamNotInstalled => ';',
            UiMode::SteamUninstall => ')',
            UiMode::Apps => '@',
            UiMode::UninstallApps => '(',
            UiMode::Tasks => '<',
            UiMode::ChromeProfiles => '&',
            UiMode::Screenshots => '\'',
            UiMode::Timers => '[',
            UiMode::Alarms => ']',
            UiMode::Notebrook => '#',
            UiMode::Realtime => '+',
            UiMode::Stats => '!',
            UiMode::Ssh => '$',
            UiMode::Emoji => ':',
            UiMode::Units => '=',
            UiMode::Vault => '*',
            UiMode::Variables => '_',
            UiMode::Paths => '/',
            UiMode::AudioInputs => '{',
            UiMode::AudioOutputs => '}',
            UiMode::GoogleCalendar => '%',
            UiMode::Check => '"',
            UiMode::Regions => return None,
        })
    }

    /// Every user-selectable mode, in the order shown by the modes menu.
    /// Regions is excluded (no trigger).
    pub const MENU_MODES: [UiMode; 27] = [
        UiMode::Commands,
        UiMode::CommandsFiles,
        UiMode::Snippets,
        UiMode::Clipboard,
        UiMode::Steam,
        UiMode::SteamNotInstalled,
        UiMode::SteamUninstall,
        UiMode::Apps,
        UiMode::UninstallApps,
        UiMode::Tasks,
        UiMode::ChromeProfiles,
        UiMode::Screenshots,
        UiMode::Timers,
        UiMode::Alarms,
        UiMode::Notebrook,
        UiMode::Realtime,
        UiMode::Stats,
        UiMode::Ssh,
        UiMode::Emoji,
        UiMode::Units,
        UiMode::Vault,
        UiMode::Variables,
        UiMode::Paths,
        UiMode::AudioInputs,
        UiMode::AudioOutputs,
        UiMode::GoogleCalendar,
        UiMode::Check,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_chars_map_to_modes() {
        assert_eq!(UiMode::from_trigger_char('-'), Some(UiMode::Snippets));
        assert_eq!(UiMode::from_trigger_char('?'), Some(UiMode::Clipboard));
        assert_eq!(UiMode::from_trigger_char('.'), Some(UiMode::Commands));
        assert_eq!(UiMode::from_trigger_char('>'), Some(UiMode::CommandsFiles));
        assert_eq!(UiMode::from_trigger_char(','), Some(UiMode::Steam));
        assert_eq!(UiMode::from_trigger_char(';'), Some(UiMode::SteamNotInstalled));
        assert_eq!(UiMode::from_trigger_char(')'), Some(UiMode::SteamUninstall));
        assert_eq!(UiMode::from_trigger_char('@'), Some(UiMode::Apps));
        assert_eq!(UiMode::from_trigger_char('('), Some(UiMode::UninstallApps));
        assert_eq!(UiMode::from_trigger_char('<'), Some(UiMode::Tasks));
        assert_eq!(UiMode::from_trigger_char('&'), Some(UiMode::ChromeProfiles));
        assert_eq!(UiMode::from_trigger_char('\''), Some(UiMode::Screenshots));
        assert_eq!(UiMode::from_trigger_char('['), Some(UiMode::Timers));
        assert_eq!(UiMode::from_trigger_char(']'), Some(UiMode::Alarms));
        assert_eq!(UiMode::from_trigger_char('#'), Some(UiMode::Notebrook));
        assert_eq!(UiMode::from_trigger_char('+'), Some(UiMode::Realtime));
        assert_eq!(UiMode::from_trigger_char('!'), Some(UiMode::Stats));
        assert_eq!(UiMode::from_trigger_char('$'), Some(UiMode::Ssh));
        assert_eq!(UiMode::from_trigger_char(':'), Some(UiMode::Emoji));
        assert_eq!(UiMode::from_trigger_char('='), Some(UiMode::Units));
        assert_eq!(UiMode::from_trigger_char('*'), Some(UiMode::Vault));
        assert_eq!(UiMode::from_trigger_char('_'), Some(UiMode::Variables));
        assert_eq!(UiMode::from_trigger_char('/'), Some(UiMode::Paths));
        assert_eq!(UiMode::from_trigger_char('{'), Some(UiMode::AudioInputs));
        assert_eq!(UiMode::from_trigger_char('}'), Some(UiMode::AudioOutputs));
        assert_eq!(UiMode::from_trigger_char('%'), Some(UiMode::GoogleCalendar));
        assert_eq!(UiMode::from_trigger_char('"'), Some(UiMode::Check));
        assert_eq!(UiMode::from_trigger_char('a'), None);
        assert_eq!(UiMode::from_trigger_char(' '), None);
    }

    #[test]
    fn menu_modes_round_trip_through_their_trigger_char() {
        for mode in UiMode::MENU_MODES {
            let c = mode.trigger_char().expect("menu mode has a trigger char");
            assert_eq!(UiMode::from_trigger_char(c), Some(mode));
        }
        assert_eq!(UiMode::Regions.trigger_char(), None);
    }

    /// Two modes sharing a trigger would make one of them unreachable by
    /// typing, and only the round-trip above would notice — after the fact.
    #[test]
    fn every_trigger_char_is_unique() {
        let mut seen = Vec::new();
        for mode in UiMode::MENU_MODES {
            let c = mode.trigger_char().expect("menu mode has a trigger char");
            assert!(!seen.contains(&c), "{c:?} triggers more than one mode");
            seen.push(c);
        }
    }
}
