//! Uninstall apps mode (`(`): finding what is installed, how big it is, and
//! starting its removal — the I/O half of [`launchtype_core::uninstall`].
//!
//! Windows reads the same registry entries "Installed apps" in Settings
//! does (both views of HKLM, and HKCU), plus the Store packages installed for
//! this user. macOS lists the application bundles in the Applications folders.
//!
//! The scan is not cheap: a good share of programs never record their size,
//! and those have their install folder measured instead. That is why the mode
//! loads on a background thread when it is entered, and never at startup.

use std::path::{Path, PathBuf};

use launchtype_core::uninstall::{InstalledProgram, UninstallTarget};

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct UninstallError(pub String);

/// Everything installed that can be removed, unsorted. Steam games are left
/// to `)` mode, which knows their real sizes and removes them through Steam.
pub fn scan_programs() -> Vec<InstalledProgram> {
    let mut found = platform_scan();
    measure_missing_sizes(&mut found);
    found.into_iter().map(|(program, _)| program).collect()
}

/// Folders a broken installer sometimes records as its install location,
/// whose size is not the program's: a drive, `Program Files`, the Windows
/// folder or anything in it, the user's profile or anything above it.
fn worth_measuring(dir: &Path) -> bool {
    use std::path::Component;
    let depth = dir.components().filter(|c| matches!(c, Component::Normal(_))).count();
    if depth < 2 || !dir.is_dir() {
        return false;
    }
    if let Some(home) = dirs::home_dir() {
        if home.starts_with(dir) {
            return false;
        }
    }
    if let Some(windows) = std::env::var_os("SystemRoot") {
        if dir.starts_with(PathBuf::from(windows)) {
            return false;
        }
    }
    true
}

/// Give the programs that did not say how big they are the size of their
/// install folder. A folder two programs claim is the size of neither, so
/// it is left alone. The folders are measured a few at a time.
fn measure_missing_sizes(found: &mut [(InstalledProgram, Option<PathBuf>)]) {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    let mut claims: HashMap<String, usize> = HashMap::new();
    for (_, location) in found.iter() {
        if let Some(location) = location {
            *claims.entry(location.to_string_lossy().to_lowercase()).or_default() += 1;
        }
    }
    let wanted: Vec<(usize, PathBuf)> = found
        .iter()
        .enumerate()
        .filter_map(|(index, (program, location))| {
            let location = location.as_ref()?;
            let alone = claims.get(&location.to_string_lossy().to_lowercase()) == Some(&1);
            (program.size.is_none() && alone && worth_measuring(location))
                .then(|| (index, location.clone()))
        })
        .collect();
    if wanted.is_empty() {
        return;
    }
    let next = AtomicUsize::new(0);
    let sizes = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4.min(wanted.len()) {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some((index, location)) = wanted.get(at) else { break };
                if let Some(size) = folder_size(location) {
                    sizes.lock().unwrap().push((*index, size));
                }
            });
        }
    });
    for (index, size) in sizes.into_inner().unwrap() {
        found[index].0.size = Some(size);
    }
}

/// The bytes under `dir`, not following links (a junction into another
/// program's folder is that program's size). `None` when `dir` itself
/// cannot be read; unreadable folders inside it are skipped.
pub fn folder_size(dir: &Path) -> Option<u64> {
    let mut total = 0u64;
    let mut pending = vec![dir.to_path_buf()];
    let mut first = true;
    while let Some(folder) = pending.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(_) if first => return None,
            Err(_) => continue,
        };
        first = false;
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                pending.push(entry.path());
            } else if let Ok(metadata) = entry.metadata() {
                total += metadata.len();
            }
        }
    }
    Some(total)
}

/// Start removing a program. MSI products and registered uninstallers are
/// started and asked nothing more: they bring up their own confirmation.
/// Store packages and bundles are removed outright, so the caller must have
/// asked first (see [`UninstallTarget::needs_confirmation`]), and this blocks
/// until the removal is done — call it off the UI thread.
pub fn uninstall(target: &UninstallTarget) -> Result<(), UninstallError> {
    platform_uninstall(target)
}

#[cfg(windows)]
fn platform_scan() -> Vec<(InstalledProgram, Option<PathBuf>)> {
    let mut found = windows_impl::registry_programs();
    found.extend(windows_impl::store_packages());
    found
}

#[cfg(windows)]
fn platform_uninstall(target: &UninstallTarget) -> Result<(), UninstallError> {
    match target {
        UninstallTarget::Msi(code) => windows_impl::shell_open(
            &crate::program::in_windows_dir(r"System32\msiexec.exe").to_string_lossy(),
            &format!("/x {code}"),
        ),
        UninstallTarget::Command(command) => {
            let (program, args) = launchtype_core::uninstall::split_command_line(command, |path| {
                Path::new(path).is_file()
            });
            windows_impl::shell_open(&windows_impl::resolve_program(&program), &args)
        }
        UninstallTarget::Package(full_name) => windows_impl::remove_package(full_name),
        UninstallTarget::Bundle(_) => Err(UninstallError("not a Windows program".into())),
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::path::{Path, PathBuf};

    use chrono::NaiveDate;
    use launchtype_core::i18n::{format_args, tr, Arg};
    use launchtype_core::uninstall::{
        expand_env, msi_product_code, parse_install_date, InstalledProgram, UninstallTarget,
    };
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    use winreg::RegKey;

    use super::UninstallError;

    const UNINSTALL_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

    fn env(name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    /// Every entry Settings would list: named, removable, not hidden as a
    /// system component, and not an update hanging off another entry.
    pub fn registry_programs() -> Vec<(InstalledProgram, Option<PathBuf>)> {
        let views = [
            (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_64KEY),
            (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY),
            (HKEY_CURRENT_USER, KEY_READ),
        ];
        let mut found: Vec<(InstalledProgram, Option<PathBuf>)> = Vec::new();
        for (root, flags) in views {
            let Ok(uninstall) = RegKey::predef(root).open_subkey_with_flags(UNINSTALL_KEY, flags) else {
                continue;
            };
            for key_name in uninstall.enum_keys().flatten() {
                let Ok(key) = uninstall.open_subkey_with_flags(&key_name, flags) else { continue };
                let Some(entry) = read_entry(&key_name, &key) else { continue };
                // The 32- and 64-bit views can both hold the same program.
                let duplicate = found.iter().any(|(other, _)| {
                    other.name == entry.0.name
                        && other.version == entry.0.version
                        && other.publisher == entry.0.publisher
                });
                if !duplicate {
                    found.push(entry);
                }
            }
        }
        found
    }

    fn read_entry(key_name: &str, key: &RegKey) -> Option<(InstalledProgram, Option<PathBuf>)> {
        let text = |name: &str| key.get_value::<String, _>(name).unwrap_or_default().trim().to_string();
        let number = |name: &str| key.get_value::<u32, _>(name).ok();

        let name = text("DisplayName");
        let uninstall_string = text("UninstallString");
        if name.is_empty()
            || uninstall_string.is_empty()
            || number("SystemComponent") == Some(1)
            || number("NoRemove") == Some(1)
            || !text("ParentKeyName").is_empty()
            || key_name.starts_with("Steam App ")
        {
            return None;
        }
        let release = text("ReleaseType").to_ascii_lowercase();
        if matches!(release.as_str(), "update" | "hotfix" | "security update" | "service pack") {
            return None;
        }
        let target = match msi_product_code(key_name, &uninstall_string, number("WindowsInstaller") == Some(1)) {
            Some(code) => UninstallTarget::Msi(code),
            None => UninstallTarget::Command(expand_env(&uninstall_string, env)),
        };
        let location = text("InstallLocation");
        let location = expand_env(location.trim_matches('"'), env);
        let location = if location.is_empty() {
            uninstaller_folder(&target)
        } else {
            Some(PathBuf::from(location))
        };
        Some((
            InstalledProgram {
                name,
                publisher: text("Publisher"),
                version: text("DisplayVersion"),
                // Kilobytes, as Settings reads it.
                size: number("EstimatedSize").filter(|kb| *kb > 0).map(|kb| kb as u64 * 1024),
                installed: parse_install_date(&text("InstallDate")),
                target,
            },
            location,
        ))
    }

    /// Where a program that recorded no install folder probably lives: most
    /// uninstallers sit in the folder they remove. Not the installer caches
    /// that keep a copy of the setup program and nothing else.
    fn uninstaller_folder(target: &UninstallTarget) -> Option<PathBuf> {
        let UninstallTarget::Command(command) = target else { return None };
        let (program, _) = launchtype_core::uninstall::split_command_line(command, |path| {
            Path::new(path).is_file()
        });
        let folder = Path::new(&program).parent()?;
        let lowered = folder.to_string_lossy().to_lowercase();
        if lowered.contains("package cache") || lowered.contains("installshield installation information") {
            return None;
        }
        Some(folder.to_path_buf())
    }

    /// The Store apps installed for this user that they could remove
    /// themselves: no frameworks, resource packs or parts of Windows.
    pub fn store_packages() -> Vec<(InstalledProgram, Option<PathBuf>)> {
        use windows::core::HSTRING;
        use windows::ApplicationModel::PackageSignatureKind;
        use windows::Management::Deployment::{PackageManager, PackageTypes};

        let Ok(manager) = PackageManager::new() else { return Vec::new() };
        // An empty SID means the current user.
        let Ok(packages) =
            manager.FindPackagesByUserSecurityIdWithPackageTypes(&HSTRING::new(), PackageTypes::Main)
        else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for package in packages {
            let skip = package.IsFramework().unwrap_or(true)
                || package.IsResourcePackage().unwrap_or(true)
                || package.SignatureKind().map_or(true, |kind| kind == PackageSignatureKind::System);
            if skip {
                continue;
            }
            let Ok(id) = package.Id() else { continue };
            let Ok(full_name) = id.FullName() else { continue };
            let mut name = package.DisplayName().map(|n| n.to_string()).unwrap_or_default();
            // An unresolved resource reference is no name to read out.
            if name.trim().is_empty() || name.starts_with("ms-resource:") {
                name = id.Name().map(|n| n.to_string()).unwrap_or_default();
            }
            if name.trim().is_empty() {
                continue;
            }
            let version = id
                .Version()
                .map(|v| format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision))
                .unwrap_or_default();
            let installed = package.InstalledDate().ok().and_then(|date| file_time_date(date.UniversalTime));
            let location = package.InstalledPath().ok().map(|path| PathBuf::from(path.to_string()));
            found.push((
                InstalledProgram {
                    name: name.trim().to_string(),
                    publisher: package.PublisherDisplayName().map(|p| p.to_string()).unwrap_or_default(),
                    version,
                    size: None,
                    installed,
                    target: UninstallTarget::Package(full_name.to_string()),
                },
                location,
            ));
        }
        found
    }

    /// A WinRT `DateTime` (100-nanosecond ticks since 1601) as a date.
    fn file_time_date(ticks: i64) -> Option<NaiveDate> {
        const UNIX_EPOCH_SECONDS: i64 = 11_644_473_600;
        let seconds = ticks / 10_000_000 - UNIX_EPOCH_SECONDS;
        chrono::DateTime::from_timestamp(seconds, 0).map(|time| time.date_naive())
    }

    /// Removing a package is silent and final; the caller has asked.
    pub fn remove_package(full_name: &str) -> Result<(), UninstallError> {
        use windows::core::HSTRING;
        use windows::Management::Deployment::PackageManager;

        let manager = PackageManager::new().map_err(|e| UninstallError(e.message()))?;
        manager
            .RemovePackageAsync(&HSTRING::from(full_name))
            .and_then(|operation| operation.get())
            .map(|_| ())
            .map_err(|e| UninstallError(e.message()))
    }

    /// A bare program name (`MsiExec.exe`, `rundll32.exe`) resolved out of the
    /// system folder or `PATH`, never out of the folder Launchtype runs from
    /// (see [`crate::program`]).
    pub fn resolve_program(program: &str) -> String {
        if program.contains('\\') || program.contains('/') {
            return program.to_string();
        }
        let system = crate::program::in_windows_dir(&format!(r"System32\{program}"));
        if system.is_file() {
            return system.to_string_lossy().into_owned();
        }
        crate::program::on_path(program)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|| program.to_string())
    }

    /// Start a program through the shell, so one whose manifest asks for
    /// administrator rights gets the UAC prompt instead of failing.
    pub fn shell_open(program: &str, args: &str) -> Result<(), UninstallError> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        fn wide(text: &str) -> Vec<u16> {
            std::ffi::OsStr::new(text).encode_wide().chain(std::iter::once(0)).collect()
        }
        let verb = wide("open");
        let file = wide(program);
        let params = wide(args);
        // The uninstaller's own folder, which some of them expect to start in.
        let folder = Path::new(program).parent().map(|p| p.to_string_lossy().into_owned());
        let folder = folder.filter(|f| !f.is_empty()).map(|f| wide(&f));
        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(file.as_ptr()),
                PCWSTR(params.as_ptr()),
                folder.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW returns a fake HINSTANCE; values > 32 mean success.
        let code = result.0 as usize;
        let program_arg = [("program", Arg::Str(program))];
        match code {
            code if code > 32 => Ok(()),
            2 | 3 => Err(UninstallError(format_args(&tr("{program} was not found"), &program_arg))),
            5 => Err(UninstallError(tr(
                "Windows refused to start the uninstaller, or the administrator prompt was cancelled",
            ))),
            code => Err(UninstallError(format_args(
                &tr("Windows could not start {program} (error {code})"),
                &[("program", Arg::Str(program)), ("code", Arg::Int(code as i64))],
            ))),
        }
    }
}

#[cfg(not(windows))]
fn platform_scan() -> Vec<(InstalledProgram, Option<PathBuf>)> {
    let mut folders = vec![PathBuf::from("/Applications")];
    if let Some(home) = dirs::home_dir() {
        folders.push(home.join("Applications"));
    }
    let mut bundles = Vec::new();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if is_bundle(&path) {
                bundles.push(path);
            } else if path.is_dir() {
                // Apps that install into a folder of their own one level down.
                if let Ok(inner) = std::fs::read_dir(&path) {
                    bundles.extend(inner.flatten().map(|e| e.path()).filter(|p| is_bundle(p)));
                }
            }
        }
    }
    bundles
        .into_iter()
        .filter_map(|path| {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let info = plist::Value::from_file(path.join("Contents/Info.plist")).ok();
            let version = info
                .as_ref()
                .and_then(|info| info.as_dictionary())
                .and_then(|info| info.get("CFBundleShortVersionString"))
                .and_then(|value| value.as_string())
                .unwrap_or_default()
                .to_string();
            let installed = std::fs::metadata(&path)
                .and_then(|m| m.created())
                .ok()
                .map(|time| chrono::DateTime::<chrono::Local>::from(time).date_naive());
            Some((
                InstalledProgram {
                    name,
                    publisher: String::new(),
                    version,
                    size: None,
                    installed,
                    target: UninstallTarget::Bundle(path.to_string_lossy().into_owned()),
                },
                Some(path),
            ))
        })
        .collect()
}

#[cfg(not(windows))]
fn is_bundle(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "app") && !path.is_symlink()
}

/// Moved to the Trash by Finder, which asks for an administrator password
/// itself when the bundle needs one, and can be put back from there.
#[cfg(not(windows))]
fn platform_uninstall(target: &UninstallTarget) -> Result<(), UninstallError> {
    let UninstallTarget::Bundle(path) = target else {
        return Err(UninstallError("not an application bundle".into()));
    };
    // The path travels as an argument, never inside the script's text.
    let output = std::process::Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "tell application \"Finder\" to delete (POSIX file (item 1 of argv))",
            "-e",
            "end run",
            path,
        ])
        .output()
        .map_err(|e| UninstallError(e.to_string()))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(UninstallError(String::from_utf8_lossy(&output.stderr).trim().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_sizes_add_up_every_file_below() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), [0u8; 10]).unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub").join("b"), [0u8; 5]).unwrap();
        assert_eq!(folder_size(dir.path()), Some(15));
        assert_eq!(folder_size(&dir.path().join("missing")), None);
    }

    #[test]
    fn roots_and_the_profile_are_not_measured() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Vendor").join("App");
        std::fs::create_dir_all(&app).unwrap();
        assert!(worth_measuring(&app));
        assert!(!worth_measuring(Path::new("/")));
        if let Some(home) = dirs::home_dir() {
            assert!(!worth_measuring(&home));
        }
    }

    #[test]
    fn a_folder_two_programs_claim_is_measured_for_neither() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Vendor").join("Shared");
        let own = dir.path().join("Vendor").join("Own");
        for folder in [&shared, &own] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("file"), [0u8; 7]).unwrap();
        }
        let program = |name: &str| InstalledProgram {
            name: name.into(),
            publisher: String::new(),
            version: String::new(),
            size: None,
            installed: None,
            target: UninstallTarget::Command(String::new()),
        };
        let mut found = vec![
            (program("one"), Some(shared.clone())),
            (program("two"), Some(shared)),
            (program("own"), Some(own)),
            (InstalledProgram { size: Some(3), ..program("sized") }, None),
        ];
        measure_missing_sizes(&mut found);
        let sizes: Vec<_> = found.iter().map(|(p, _)| p.size).collect();
        assert_eq!(sizes, [None, None, Some(7), Some(3)]);
    }

    /// Reads the real machine: every program listed has a name, and the scan
    /// does not fall over on whatever installers wrote.
    #[test]
    fn this_machine_lists_named_programs() {
        for program in scan_programs() {
            assert!(!program.name.trim().is_empty());
        }
    }
}
