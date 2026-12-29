//! Finding Google Chrome's profiles on this machine, for `&` mode. What the
//! file says is read by [`launchtype_core::chrome`].

use std::path::PathBuf;

use launchtype_core::chrome::{parse_profiles, Profile};
use launchtype_core::portable::VarValue;

/// The folder Chrome keeps its profiles in.
fn user_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    return Some(dirs::data_local_dir()?.join(r"Google\Chrome\User Data"));
    #[cfg(target_os = "macos")]
    return Some(dirs::config_dir()?.join("Google/Chrome"));
    #[cfg(not(any(windows, target_os = "macos")))]
    return Some(dirs::config_dir()?.join("google-chrome"));
}

/// Chrome's profiles, in its own order. Empty when Chrome is not installed,
/// even if it left its profiles behind: there is nothing to open them with.
pub fn profiles() -> Vec<Profile> {
    if !matches!(crate::portable::vars().get("chrome"), Some(VarValue::Path(_))) {
        return Vec::new();
    }
    user_data_dir()
        .and_then(|dir| std::fs::read_to_string(dir.join("Local State")).ok())
        .map(|text| parse_profiles(&text))
        .unwrap_or_default()
}

/// `directory` if this machine's Chrome has that profile, otherwise empty.
///
/// Asked before every launch, because Chrome *creates* a profile it is told to
/// open and does not have: one deleted since it was chosen, or chosen on
/// another machine, would come back as a new and empty one.
pub fn existing(directory: &str) -> &str {
    let exists = !directory.is_empty()
        && user_data_dir().is_some_and(|dir| dir.join(directory).is_dir());
    if exists {
        directory
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever this machine has, including no Chrome at all.
    #[test]
    fn every_profile_listed_exists() {
        for profile in profiles() {
            assert_eq!(existing(&profile.directory), profile.directory);
        }
        assert_eq!(existing(""), "");
        assert_eq!(existing("no such profile"), "");
    }
}
