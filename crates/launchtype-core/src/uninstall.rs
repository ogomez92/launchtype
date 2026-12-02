//! Uninstall apps mode (`(`): the pure half — what an installed program is,
//! the orders the list can be sorted in, and the rules for reading the
//! uninstall entries Windows keeps in the registry. The I/O lives in
//! `launchtype_services::uninstall`.

use chrono::NaiveDate;

/// How a program is removed, decided when it is listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UninstallTarget {
    /// A Windows Installer product: `msiexec /x {code}`, which asks "Are you
    /// sure?" itself before removing anything.
    Msi(String),
    /// The command line a program registered for its own uninstaller, run as
    /// written. The uninstaller asks for confirmation the way it always does.
    Command(String),
    /// A Store (MSIX/AppX) package, by its full name. Windows removes these
    /// without asking, so Launchtype asks first.
    Package(String),
    /// A macOS application bundle, moved to the Trash. Also silent, so also
    /// asked about first.
    Bundle(String),
}

impl UninstallTarget {
    /// Whether removing it happens without the program asking first, so the
    /// launcher has to.
    pub fn needs_confirmation(&self) -> bool {
        matches!(self, UninstallTarget::Package(_) | UninstallTarget::Bundle(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledProgram {
    pub name: String,
    /// Empty when the program does not say.
    pub publisher: String,
    pub version: String,
    /// Bytes, `None` when neither the program says nor its folder could be
    /// measured.
    pub size: Option<u64>,
    pub installed: Option<NaiveDate>,
    pub target: UninstallTarget,
}

/// The orders the list can be shown in, as the dropdown offers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UninstallSort {
    /// Largest first: what someone freeing space wants at the top.
    #[default]
    Size,
    Name,
    /// Newest first: what was installed yesterday and is not wanted.
    InstallDate,
    Publisher,
}

impl UninstallSort {
    /// Dropdown order; the index of each is its position in the control.
    pub const ALL: [UninstallSort; 4] =
        [UninstallSort::Size, UninstallSort::Name, UninstallSort::InstallDate, UninstallSort::Publisher];

    /// How it is kept in settings.json. Strings, so a value this version does
    /// not know falls back to size instead of failing the whole file.
    pub fn key(self) -> &'static str {
        match self {
            UninstallSort::Size => "size",
            UninstallSort::Name => "name",
            UninstallSort::InstallDate => "date",
            UninstallSort::Publisher => "publisher",
        }
    }

    pub fn from_key(key: &str) -> UninstallSort {
        UninstallSort::ALL.into_iter().find(|sort| sort.key() == key).unwrap_or_default()
    }

    pub fn index(self) -> usize {
        UninstallSort::ALL.iter().position(|sort| *sort == self).unwrap_or(0)
    }

    pub fn from_index(index: usize) -> UninstallSort {
        UninstallSort::ALL.get(index).copied().unwrap_or_default()
    }
}

fn name_key(program: &InstalledProgram) -> String {
    crate::i18n::fold(&program.name)
}

/// Sort in place. Whatever the order, a program missing the value sorted on
/// goes last, and ties fall back to the name.
pub fn sort_programs(programs: &mut [InstalledProgram], sort: UninstallSort) {
    match sort {
        UninstallSort::Size => programs.sort_by(|a, b| {
            b.size.cmp(&a.size).then_with(|| name_key(a).cmp(&name_key(b)))
        }),
        UninstallSort::Name => programs.sort_by_key(name_key),
        UninstallSort::InstallDate => programs.sort_by(|a, b| {
            b.installed.cmp(&a.installed).then_with(|| name_key(a).cmp(&name_key(b)))
        }),
        UninstallSort::Publisher => programs.sort_by(|a, b| {
            let publisher = |p: &InstalledProgram| crate::i18n::fold(&p.publisher);
            (a.publisher.is_empty(), publisher(a), name_key(a)).cmp(&(
                b.publisher.is_empty(),
                publisher(b),
                name_key(b),
            ))
        }),
    }
}

/// The registry's `InstallDate`, which installers write as `YYYYMMDD`.
/// Some write other shapes; those are treated as unknown.
pub fn parse_install_date(text: &str) -> Option<NaiveDate> {
    let text = text.trim();
    if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    NaiveDate::parse_from_str(text, "%Y%m%d").ok()
}

/// A Windows Installer product code (`{8-4-4-4-12}` hex), or `None`.
fn product_code(text: &str) -> Option<&str> {
    let inner = text.strip_prefix('{')?.strip_suffix('}')?;
    let groups: Vec<&str> = inner.split('-').collect();
    let lengths = [8, 4, 4, 4, 12];
    let valid = groups.len() == lengths.len()
        && groups
            .iter()
            .zip(lengths)
            .all(|(group, len)| group.len() == len && group.bytes().all(|b| b.is_ascii_hexdigit()));
    valid.then_some(text)
}

/// The product code of an MSI-installed program, when the entry is one.
///
/// MSI registers its products under their product code and points the
/// uninstall string at `MsiExec.exe /I{code}` — `/I`, which opens the
/// change/repair/remove wizard. Asking for `/x` instead goes straight to
/// the removal, the way Windows' own Settings does it.
pub fn msi_product_code(key_name: &str, uninstall_string: &str, windows_installer: bool) -> Option<String> {
    let lowered = uninstall_string.to_ascii_lowercase();
    if !(windows_installer || lowered.contains("msiexec")) {
        return None;
    }
    if let Some(code) = product_code(key_name) {
        return Some(code.to_string());
    }
    // Some MSI entries live under another key name: read the code off the
    // command line instead.
    let start = uninstall_string.find('{')?;
    let end = start + uninstall_string[start..].find('}')?;
    product_code(&uninstall_string[start..=end]).map(str::to_string)
}

/// Split a registered uninstall command line into the program and its
/// arguments, the way Windows itself reads one that is not quoted: the
/// shortest run of space-separated words naming a file that exists is the
/// program (`C:\Program Files\App\uninstall.exe /S` has no quotes and still
/// works). `exists` says whether a candidate is a file; `.exe` is tried as
/// well when the candidate has no extension.
pub fn split_command_line(command: &str, exists: impl Fn(&str) -> bool) -> (String, String) {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return match rest.find('"') {
            Some(end) => (rest[..end].to_string(), rest[end + 1..].trim().to_string()),
            None => (rest.to_string(), String::new()),
        };
    }
    let spaces: Vec<usize> =
        command.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i).collect();
    for &end in spaces.iter().chain(std::iter::once(&command.len())) {
        let candidate = &command[..end];
        let has_extension = std::path::Path::new(candidate).extension().is_some();
        if exists(candidate) || (!has_extension && exists(&format!("{candidate}.exe"))) {
            return (candidate.to_string(), command[end..].trim().to_string());
        }
    }
    // Nothing exists: hand over the first word and let the launch fail with
    // a reason, rather than guessing further.
    match command.split_once(' ') {
        Some((program, args)) => (program.to_string(), args.trim().to_string()),
        None => (command.to_string(), String::new()),
    }
}

/// Expand `%NAME%` references from `lookup`, which registry values of type
/// `REG_EXPAND_SZ` hold (`%ProgramFiles%\App\uninstall.exe`). Unknown names
/// are left as written.
pub fn expand_env(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => match lookup(&after[..end]) {
                Some(value) => {
                    out.push_str(&value);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push('%');
                    rest = after;
                }
            },
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(name: &str, publisher: &str, size: Option<u64>, date: Option<(i32, u32, u32)>) -> InstalledProgram {
        InstalledProgram {
            name: name.into(),
            publisher: publisher.into(),
            version: String::new(),
            size,
            installed: date.and_then(|(y, m, d)| NaiveDate::from_ymd_opt(y, m, d)),
            target: UninstallTarget::Command(String::new()),
        }
    }

    fn names(programs: &[InstalledProgram]) -> Vec<&str> {
        programs.iter().map(|p| p.name.as_str()).collect()
    }

    fn sample() -> Vec<InstalledProgram> {
        vec![
            program("zip", "Igor", Some(5), Some((2024, 1, 1))),
            program("Älbum", "", None, None),
            program("big", "Adobe", Some(900), Some((2026, 11, 1))),
            program("Also big", "adobe", Some(900), Some((2025, 5, 5))),
        ]
    }

    #[test]
    fn sorts_largest_first_with_unknown_sizes_last() {
        let mut programs = sample();
        sort_programs(&mut programs, UninstallSort::Size);
        assert_eq!(names(&programs), ["Also big", "big", "zip", "Älbum"]);
    }

    #[test]
    fn sorts_by_name_ignoring_case_and_accents() {
        let mut programs = sample();
        sort_programs(&mut programs, UninstallSort::Name);
        assert_eq!(names(&programs), ["Älbum", "Also big", "big", "zip"]);
    }

    #[test]
    fn sorts_newest_first_with_unknown_dates_last() {
        let mut programs = sample();
        sort_programs(&mut programs, UninstallSort::InstallDate);
        assert_eq!(names(&programs), ["big", "Also big", "zip", "Älbum"]);
    }

    #[test]
    fn sorts_by_publisher_with_none_last() {
        let mut programs = sample();
        sort_programs(&mut programs, UninstallSort::Publisher);
        assert_eq!(names(&programs), ["Also big", "big", "zip", "Älbum"]);
    }

    #[test]
    fn sort_keys_round_trip_and_unknown_falls_back_to_size() {
        for sort in UninstallSort::ALL {
            assert_eq!(UninstallSort::from_key(sort.key()), sort);
            assert_eq!(UninstallSort::from_index(sort.index()), sort);
        }
        assert_eq!(UninstallSort::from_key("colour"), UninstallSort::Size);
        assert_eq!(UninstallSort::from_index(99), UninstallSort::Size);
    }

    #[test]
    fn install_dates_are_read_as_yyyymmdd() {
        assert_eq!(parse_install_date("20261030"), NaiveDate::from_ymd_opt(2026, 10, 30));
        assert_eq!(parse_install_date(" 20261030 "), NaiveDate::from_ymd_opt(2026, 10, 30));
        assert_eq!(parse_install_date("2026-10-30"), None);
        assert_eq!(parse_install_date("20261340"), None);
        assert_eq!(parse_install_date(""), None);
    }

    #[test]
    fn msi_products_are_found_by_key_or_command() {
        let code = "{23170F69-40C1-2702-2600-000001000000}";
        assert_eq!(
            msi_product_code(code, &format!("MsiExec.exe /I{code}"), true),
            Some(code.to_string())
        );
        assert_eq!(
            msi_product_code("Some App", &format!("MsiExec.exe /X{code}"), false),
            Some(code.to_string())
        );
        assert_eq!(msi_product_code(code, r#""C:\App\unins000.exe""#, false), None);
        assert_eq!(msi_product_code("{not-a-code}", "MsiExec.exe /I{nope}", true), None);
    }

    #[test]
    fn quoted_programs_split_at_the_closing_quote() {
        let never = |_: &str| false;
        assert_eq!(
            split_command_line(r#""C:\Program Files\App\unins000.exe" /SILENT"#, never),
            (r"C:\Program Files\App\unins000.exe".into(), "/SILENT".into())
        );
        assert_eq!(
            split_command_line(r#""C:\App\u.exe""#, never),
            (r"C:\App\u.exe".into(), String::new())
        );
    }

    #[test]
    fn unquoted_programs_are_the_shortest_path_that_exists() {
        let exists = |path: &str| path == r"C:\Program Files\My App\uninstall.exe";
        assert_eq!(
            split_command_line(r"C:\Program Files\My App\uninstall.exe /S", exists),
            (r"C:\Program Files\My App\uninstall.exe".into(), "/S".into())
        );
        let exists = |path: &str| path == r"C:\Tools\remove.exe";
        assert_eq!(
            split_command_line(r"C:\Tools\remove --all", exists),
            (r"C:\Tools\remove".into(), "--all".into())
        );
        assert_eq!(
            split_command_line("rundll32.exe shell32.dll,Foo", |_| false),
            ("rundll32.exe".into(), "shell32.dll,Foo".into())
        );
    }

    #[test]
    fn environment_references_expand() {
        let lookup = |name: &str| (name.eq_ignore_ascii_case("ProgramFiles")).then(|| r"C:\Program Files".to_string());
        assert_eq!(
            expand_env(r"%ProgramFiles%\App\u.exe", lookup),
            r"C:\Program Files\App\u.exe"
        );
        assert_eq!(expand_env("100% sure %UNKNOWN% x", lookup), "100% sure %UNKNOWN% x");
        assert_eq!(expand_env("%%", lookup), "%%");
    }

    #[test]
    fn only_silent_removals_need_asking() {
        assert!(UninstallTarget::Package("p".into()).needs_confirmation());
        assert!(UninstallTarget::Bundle("/Applications/A.app".into()).needs_confirmation());
        assert!(!UninstallTarget::Msi("{x}".into()).needs_confirmation());
        assert!(!UninstallTarget::Command("u.exe".into()).needs_confirmation());
    }
}
