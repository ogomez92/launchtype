//! Task manager mode (`<`): reading what is running, and ending it — the I/O
//! half of [`launchtype_core::tasks`].
//!
//! A task is ended by name, and the processes behind the name are looked up
//! again at that moment rather than taken from the list on screen. The list
//! may be minutes old by then, and Windows hands the ID of a process that has
//! gone to the next one that starts: ending a remembered ID could end
//! something else entirely.

use std::time::{Duration, Instant};

use launchtype_core::tasks::{same_program, Process};
use sysinfo::{ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};

/// How long CPU use is measured for. Short, because entering the mode waits
/// for it, but not so short that a busy program reads as idle.
const CPU_SAMPLE: Duration = Duration::from_millis(200);

/// How long a process is given to go once it has been told to.
const TIME_TO_EXIT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndError {
    /// It had already closed.
    NotRunning,
    /// The administrator prompt was turned down.
    AdminDeclined,
    /// Still running, even with administrator rights.
    StillRunning,
}

/// The file name Launchtype itself is running under, to leave it out.
pub fn own_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

fn snapshot(system: &mut System, what: ProcessRefreshKind) {
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, what.without_tasks());
}

/// Everything running, with its memory and what CPU it is using now. Blocks
/// for [`CPU_SAMPLE`].
///
/// CPU use is worked out here from the time each process has spent running,
/// read twice. sysinfo's own figure needs a third reading on Windows: after
/// two it is still the average since the process started.
pub fn scan() -> Vec<Process> {
    let what = ProcessRefreshKind::nothing().with_memory().with_cpu();
    let mut system = System::new();
    snapshot(&mut system, what);
    let started = Instant::now();
    let before: std::collections::HashMap<_, _> = system
        .processes()
        .iter()
        .map(|(pid, process)| (*pid, process.accumulated_cpu_time()))
        .collect();
    std::thread::sleep(CPU_SAMPLE);
    snapshot(&mut system, what);

    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    let available = started.elapsed().as_millis() as f32 * cores as f32;
    system
        .processes()
        .iter()
        .filter(|(_, process)| process.status() != ProcessStatus::Zombie)
        .map(|(pid, process)| {
            let spent = process
                .accumulated_cpu_time()
                .saturating_sub(before.get(pid).copied().unwrap_or(0));
            Process {
                pid: pid.as_u32(),
                name: process.name().to_string_lossy().into_owned(),
                memory: process.memory(),
                cpu: (spent as f32 / available * 100.0).min(100.0),
            }
        })
        .collect()
}

/// One particular process. The ID alone is not enough to say it is still the
/// same one a moment later; with the time it started, it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Instance {
    pid: u32,
    started: u64,
}

fn running() -> Vec<(Instance, String)> {
    let mut system = System::new();
    snapshot(&mut system, ProcessRefreshKind::nothing());
    system
        .processes()
        .iter()
        // A process that has ended but whose parent has not asked how it went.
        .filter(|(_, process)| process.status() != ProcessStatus::Zombie)
        .map(|(pid, process)| {
            let instance = Instance { pid: pid.as_u32(), started: process.start_time() };
            (instance, process.name().to_string_lossy().into_owned())
        })
        .collect()
}

/// Wait for processes to go, and return the ones that did not in time.
fn wait_for_exit(mut instances: Vec<Instance>) -> Vec<Instance> {
    let deadline = Instant::now() + TIME_TO_EXIT;
    loop {
        if instances.is_empty() {
            return instances;
        }
        let running = running();
        instances.retain(|instance| running.iter().any(|(other, _)| other == instance));
        if instances.is_empty() || Instant::now() >= deadline {
            return instances;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// End every instance of the program called `name`, asking for administrator
/// rights if any of them will not end without. Says how many there were.
///
/// Blocks until they are gone, and for as long as an administrator prompt is
/// up: call it off the UI thread.
pub fn end(name: &str) -> Result<usize, EndError> {
    let instances: Vec<Instance> = running()
        .into_iter()
        .filter(|(_, other)| same_program(other, name))
        .map(|(instance, _)| instance)
        .collect();
    let count = instances.len();
    if count == 0 {
        return Err(EndError::NotRunning);
    }
    let left = end_as_user(instances);
    if left.is_empty() {
        return Ok(count);
    }
    end_as_admin(name, &left)?;
    if wait_for_exit(left).is_empty() {
        Ok(count)
    } else {
        Err(EndError::StillRunning)
    }
}

/// End what the user running Launchtype may end, and return what is left.
fn end_as_user(instances: Vec<Instance>) -> Vec<Instance> {
    let mut left = instances;
    let mut refused = Vec::new();
    // A Mac program is asked first, which lets it tidy up after itself.
    // Windows has no such request that every program would hear.
    let attempts: &[bool] = if cfg!(windows) { &[true] } else { &[false, true] };
    for &force in attempts {
        let (told, not_told): (Vec<_>, Vec<_>) =
            left.into_iter().partition(|instance| tell_to_end(instance.pid, force));
        refused.extend(not_told);
        // Only the ones that were told are worth waiting for.
        left = wait_for_exit(told);
    }
    // One that could not be told may have gone by itself in the meantime.
    let running = running();
    left.extend(refused);
    left.retain(|instance| running.iter().any(|(other, _)| other == instance));
    left
}

/// Tell a process to end; whether we were allowed to.
#[cfg(windows)]
fn tell_to_end(pid: u32, _force: bool) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

    // SAFETY: the handle is checked, used and closed here, and nothing else
    // holds it.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, pid) else { return false };
        let told = TerminateProcess(process, 1).is_ok();
        let _ = CloseHandle(process);
        told
    }
}

#[cfg(not(windows))]
fn tell_to_end(pid: u32, force: bool) -> bool {
    let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
    // SAFETY: takes two numbers and touches none of our memory. The ID comes
    // from the process list, so it is never one of the values (0, negatives)
    // that mean a whole group of processes.
    unsafe { libc::kill(pid as libc::pid_t, signal) == 0 }
}

/// End the program from a process with administrator rights, after the UAC
/// prompt. By name rather than by ID: the prompt can stay up for minutes, and
/// the IDs may belong to something else by the time it is answered.
#[cfg(windows)]
fn end_as_admin(name: &str, _left: &[Instance]) -> Result<(), EndError> {
    use windows::core::{w, HRESULT, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::System::Threading::WaitForSingleObject;
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
        SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    // ShellExecuteEx may go through shell extensions, which need COM.
    let _com = crate::apps::ComGuard::new();
    let program = wide(&crate::program::in_windows_dir(r"System32\taskkill.exe").to_string_lossy());
    let arguments = wide(&format!("/F /IM {}", crate::runner::quote_argument(name)));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        // taskkill is a console program, and its window has nothing to say.
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the strings outlive the call, and the process handle it fills in
    // is ours to close.
    unsafe {
        if let Err(error) = ShellExecuteExW(&mut info) {
            log::warn!("could not start taskkill as administrator: {error}");
            return Err(if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                EndError::AdminDeclined
            } else {
                EndError::StillRunning
            });
        }
        if !info.hProcess.is_invalid() {
            WaitForSingleObject(info.hProcess, TIME_TO_EXIT.as_millis() as u32);
            let _ = CloseHandle(info.hProcess);
        }
    }
    Ok(())
}

/// The same on macOS, which asks for an administrator's password.
#[cfg(not(windows))]
fn end_as_admin(name: &str, left: &[Instance]) -> Result<(), EndError> {
    use launchtype_core::i18n::{format_args, tr, Arg};

    let pids: Vec<String> = left.iter().map(|instance| instance.pid.to_string()).collect();
    let prompt = format_args(
        &tr("Launchtype needs administrator rights to end {name}."),
        &[("name", Arg::Str(name))],
    );
    // The name travels as an argument, never inside the script's text, and
    // the only thing that reaches the shell is numbers.
    let output = std::process::Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "do shell script \"/bin/kill -9 \" & (item 1 of argv) with prompt (item 2 of argv) with administrator privileges",
            "-e",
            "end run",
            &pids.join(" "),
            &prompt,
        ])
        .output()
        .map_err(|error| {
            log::warn!("could not ask for administrator rights: {error}");
            EndError::StillRunning
        })?;
    let problem = String::from_utf8_lossy(&output.stderr);
    // -128 is AppleScript's "User canceled". Any other failure may only mean
    // that one of them had gone already, so what is left running decides.
    if !output.status.success() && problem.contains("-128") {
        return Err(EndError::AdminDeclined);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: &str = "LAUNCHTYPE_TEST_IDLE";

    /// Not a test of anything: it is what the programs started below run.
    /// Does nothing unless they are the ones running it.
    #[test]
    #[ignore = "run by the other tests in this module"]
    fn idle() {
        if std::env::var_os(IDLE).is_some() {
            std::thread::sleep(Duration::from_secs(60));
        }
    }

    /// `count` running instances of a program called `name`, which is this
    /// test program under another name.
    struct Program {
        children: Vec<std::process::Child>,
        name: String,
        _folder: tempfile::TempDir,
    }

    impl Program {
        fn start(name: &str, count: usize) -> Program {
            let folder = tempfile::tempdir().unwrap();
            let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
            let path = folder.path().join(&name);
            std::fs::copy(std::env::current_exe().unwrap(), &path).unwrap();
            let children = (0..count)
                .map(|_| {
                    std::process::Command::new(&path)
                        .args(["--ignored", "--exact", "tasks::tests::idle"])
                        .env(IDLE, "1")
                        .stdout(std::process::Stdio::null())
                        .spawn()
                        .unwrap()
                })
                .collect();
            Program { children, name, _folder: folder }
        }

        fn all_ended(&mut self) -> bool {
            self.children.iter_mut().all(|child| child.try_wait().unwrap().is_some())
        }
    }

    impl Drop for Program {
        fn drop(&mut self) {
            for child in &mut self.children {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    #[test]
    fn the_scan_finds_this_program_and_its_memory() {
        let own = own_name();
        let processes = scan();
        let this = processes
            .iter()
            .find(|process| process.pid == std::process::id())
            .expect("this test is running");
        // Linux cuts process names off at 15 characters.
        assert!(own.starts_with(&this.name), "{own} is listed as {}", this.name);
        assert!(this.memory > 0);
        assert!(processes.iter().all(|process| (0.0..=100.0).contains(&process.cpu)));
    }

    /// Current use, not the average since it started: a program that has only
    /// just become busy is the one being looked for.
    #[test]
    fn a_busy_program_shows_as_using_the_cpu() {
        let stop = std::sync::atomic::AtomicBool::new(false);
        let own_cpu = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            });
            let own = scan().into_iter().find(|process| process.pid == std::process::id());
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            own.unwrap().cpu
        });
        assert!(own_cpu > 0.0);
    }

    #[test]
    fn ending_a_task_ends_every_instance_and_nothing_else() {
        let mut program = Program::start("lt-test-many", 3);
        let mut bystander = Program::start("lt-test-other", 1);
        // Asked for in another case, as Windows may well list it.
        assert_eq!(end(&program.name.to_uppercase()), Ok(3));
        assert!(program.all_ended());
        assert!(!bystander.all_ended());
    }

    #[test]
    fn a_program_that_has_closed_is_not_running() {
        assert_eq!(end("lt-test-nothing-is-called-this"), Err(EndError::NotRunning));
    }

    /// The administrator half on its own, by hand because it brings up the
    /// prompt: `cargo test -p launchtype-services -- --ignored as_admin`
    #[test]
    #[ignore = "asks for administrator rights"]
    fn a_task_can_be_ended_as_admin() {
        let mut program = Program::start("lt-test-admin", 2);
        let instances: Vec<Instance> = running()
            .into_iter()
            .filter(|(_, name)| same_program(name, &program.name))
            .map(|(instance, _)| instance)
            .collect();
        assert_eq!(instances.len(), 2);
        assert_eq!(end_as_admin(&program.name, &instances), Ok(()));
        assert_eq!(wait_for_exit(instances), []);
        assert!(program.all_ended());
    }
}
