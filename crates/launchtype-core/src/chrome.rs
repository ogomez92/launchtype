//! Google Chrome's profiles, for `&` mode: reading them out of the `Local
//! State` file Chrome keeps them in, and the switch that opens Chrome in one.

use serde_json::Value;

/// Followed by a profile's folder name, opens Chrome in that profile.
pub const PROFILE_SWITCH: &str = "--profile-directory=";

/// Switches that already say whose Chrome a command opens, without their
/// leading dashes.
const SWITCHES_THAT_CHOOSE: [&str; 3] = ["profile-directory", "user-data-dir", "guest"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// The folder Chrome keeps it in (`Default`, `Profile 1`), which is the
    /// name the switch knows it by.
    pub directory: String,
    /// What Chrome calls it on screen.
    pub name: String,
    /// The Google account signed in to it, or empty.
    pub account: String,
}

impl Profile {
    /// The account goes last: it is what tells two profiles called "Work"
    /// apart, and it is long to listen to.
    pub fn label(&self) -> String {
        if self.account.is_empty() {
            self.name.clone()
        } else {
            format!("{}, {}", self.name, self.account)
        }
    }
}

/// The profiles in the text of a `Local State` file, in the order Chrome's own
/// profile menu has them. Empty when the text is not one.
pub fn parse_profiles(local_state: &str) -> Vec<Profile> {
    let Ok(state) = serde_json::from_str::<Value>(local_state) else { return Vec::new() };
    let Some(cache) = state["profile"]["info_cache"].as_object() else { return Vec::new() };
    let order: Vec<&str> = state["profile"]["profiles_order"]
        .as_array()
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut profiles: Vec<Profile> = cache
        .iter()
        // Guest windows and the like: gone as soon as they are closed.
        .filter(|(_, info)| info["is_ephemeral"].as_bool() != Some(true))
        .map(|(directory, info)| Profile {
            directory: directory.clone(),
            name: info["name"].as_str().filter(|name| !name.is_empty()).unwrap_or(directory).into(),
            account: info["user_name"].as_str().unwrap_or_default().into(),
        })
        .collect();
    profiles.sort_by_key(|profile| {
        let place = order.iter().position(|name| *name == profile.directory);
        (place.unwrap_or(usize::MAX), profile.name.to_lowercase())
    });
    profiles
}

/// Chrome's arguments with the switch for `directory` added, unless they
/// already say which profile they want or there is none to add.
pub fn with_profile(mut args: Vec<String>, directory: &str) -> Vec<String> {
    let chosen_already = args.iter().filter(|arg| arg.starts_with('-')).any(|arg| {
        let switch = arg.trim_start_matches('-').to_lowercase();
        SWITCHES_THAT_CHOOSE.iter().any(|name| switch.starts_with(name))
    });
    if !directory.is_empty() && !chosen_already {
        args.insert(0, format!("{PROFILE_SWITCH}{directory}"));
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL_STATE: &str = r#"{"browser": {}, "profile": {
        "info_cache": {
            "Default": {"name": "Home", "user_name": ""},
            "Guest Profile": {"name": "Guest", "is_ephemeral": true},
            "Profile 1": {"name": "Work", "user_name": "me@example.com"},
            "Profile 2": {"name": "", "user_name": ""}
        },
        "last_used": "Default",
        "profiles_order": ["Profile 1", "Default"]
    }}"#;

    #[test]
    fn profiles_come_in_chromes_own_order() {
        let profiles = parse_profiles(LOCAL_STATE);
        let labels: Vec<String> = profiles.iter().map(Profile::label).collect();
        assert_eq!(labels, ["Work, me@example.com", "Home", "Profile 2"]);
        assert_eq!(profiles[0].directory, "Profile 1");
    }

    #[test]
    fn anything_else_has_no_profiles() {
        assert!(parse_profiles("").is_empty());
        assert!(parse_profiles("[]").is_empty());
        assert!(parse_profiles(r#"{"profile": {"info_cache": 3}}"#).is_empty());
    }

    fn args(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn the_profile_is_added_ahead_of_the_address() {
        assert_eq!(
            with_profile(args(&["https://example.com"]), "Profile 1"),
            ["--profile-directory=Profile 1", "https://example.com"]
        );
        assert_eq!(with_profile(args(&["https://example.com"]), ""), ["https://example.com"]);
    }

    /// A command written for one profile keeps opening in that one.
    #[test]
    fn a_command_that_names_a_profile_keeps_it() {
        for own in ["--profile-directory=Default", "--Profile-Directory=x", "--user-data-dir=C:\\x", "--guest"] {
            assert_eq!(with_profile(args(&[own, "a.com"]), "Profile 1"), [own, "a.com"]);
        }
        let address = "https://example.com/--guest";
        assert_eq!(with_profile(args(&[address]), "Default").len(), 2);
    }
}
