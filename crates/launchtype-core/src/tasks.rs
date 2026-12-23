//! Task manager mode (`<`): the pure half — how running processes are grouped
//! into tasks, the orders the list can be sorted in, what a row says, and what
//! must not be offered at all. Listing and ending them is
//! `launchtype_services::tasks`.

use crate::i18n::{fold, format_args, tr, Arg};
use crate::sort::SortOrder;
use crate::steam::format_size;

/// One running process, as the scan reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pub pid: u32,
    /// The program's file name (`chrome.exe`, `Safari`).
    pub name: String,
    /// Bytes in memory.
    pub memory: u64,
    /// Percent of the whole machine, so every core busy is 100.
    pub cpu: f32,
}

/// Every running instance of one program, which end together.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    /// The program's file name, which is what identifies the task: the
    /// processes behind it come and go while the list is on screen.
    pub name: String,
    pub instances: usize,
    pub memory: u64,
    pub cpu: f32,
}

/// The orders the list can be shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskSort {
    /// Most first, like the rest but the name: what is slowing the machine
    /// down is what someone opens a task manager to find.
    #[default]
    Memory,
    Cpu,
    Name,
    Instances,
}

impl SortOrder for TaskSort {
    const ALL: &'static [TaskSort] =
        &[TaskSort::Memory, TaskSort::Cpu, TaskSort::Name, TaskSort::Instances];

    fn key(self) -> &'static str {
        match self {
            TaskSort::Memory => "memory",
            TaskSort::Cpu => "cpu",
            TaskSort::Name => "name",
            TaskSort::Instances => "instances",
        }
    }

    fn name(self) -> String {
        match self {
            TaskSort::Memory => tr("Memory, most first"),
            TaskSort::Cpu => tr("CPU, most first"),
            TaskSort::Name => tr("Name"),
            TaskSort::Instances => tr("Instances, most first"),
        }
    }
}

/// Processes the system cannot run without. Ending one crashes the machine or
/// signs the user out, with everything they had open, so they are left out of
/// the list. The rest are only worth ending or not, and that is for the user
/// to say.
const VITAL: &[&str] = &[
    // Windows. `svchost.exe` is here because its instances cannot be told
    // apart by name, and among them are services Windows stops without.
    "[system process]",
    "system",
    "system idle process",
    "secure system",
    "registry",
    "memory compression",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "svchost.exe",
    // macOS.
    "kernel_task",
    "launchd",
    "loginwindow",
    "windowserver",
];

/// Whether two file names are the same program. Windows does not tell case
/// apart in file names, and neither does a Mac by default.
pub fn same_program(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Whether a program may be offered for ending: not one the system needs, and
/// not Launchtype itself, which has its own Exit button.
pub fn can_be_ended(name: &str, own_name: &str) -> bool {
    !name.is_empty() && !VITAL.contains(&name.to_lowercase().as_str()) && !same_program(name, own_name)
}

/// Gather processes into tasks, one per program, leaving out the ones that
/// must not be ended. Unsorted.
pub fn group(processes: &[Process], own_name: &str) -> Vec<Task> {
    let mut tasks: Vec<Task> = Vec::new();
    let mut positions = std::collections::HashMap::new();
    for process in processes.iter().filter(|process| can_be_ended(&process.name, own_name)) {
        let position = *positions.entry(process.name.to_lowercase()).or_insert_with(|| {
            tasks.push(Task { name: process.name.clone(), instances: 0, memory: 0, cpu: 0.0 });
            tasks.len() - 1
        });
        let task = &mut tasks[position];
        task.instances += 1;
        task.memory += process.memory;
        task.cpu += process.cpu;
    }
    tasks
}

/// Sort in place. Ties fall back to the name.
pub fn sort_tasks(tasks: &mut [Task], sort: TaskSort) {
    tasks.sort_by_cached_key(|task| fold(&task.name));
    match sort {
        TaskSort::Memory => tasks.sort_by_key(|task| std::cmp::Reverse(task.memory)),
        TaskSort::Cpu => tasks.sort_by(|a, b| b.cpu.total_cmp(&a.cpu)),
        TaskSort::Name => {}
        TaskSort::Instances => tasks.sort_by_key(|task| std::cmp::Reverse(task.instances)),
    }
}

impl Task {
    /// The name as it is read out: without the `.exe` nearly every Windows
    /// program ends in, which a screen reader spells out on every row.
    pub fn display_name(&self) -> &str {
        display_name(&self.name)
    }

    /// The row: the name, then what the list is sorted by, so it is heard
    /// first why the row is where it is.
    pub fn label(&self, sort: TaskSort) -> String {
        let memory = format_size(self.memory);
        let instances = (self.instances > 1).then(|| {
            format_args(&tr("{count} instances"), &[("count", Arg::Int(self.instances as i64))])
        });
        let mut parts = vec![self.display_name().to_string()];
        match sort {
            TaskSort::Memory | TaskSort::Name => {
                parts.push(memory);
                parts.extend(instances);
            }
            TaskSort::Cpu => {
                parts.push(format_args(
                    &tr("{percent:.1f}% CPU"),
                    &[("percent", Arg::Float(self.cpu.into()))],
                ));
                parts.extend(instances);
            }
            TaskSort::Instances => {
                parts.extend(instances);
                parts.push(memory);
            }
        }
        parts.join(", ")
    }
}

/// See [`Task::display_name`].
pub fn display_name(name: &str) -> &str {
    let stem = name.len().saturating_sub(4);
    match name.get(stem..) {
        Some(extension) if stem > 0 && extension.eq_ignore_ascii_case(".exe") => &name[..stem],
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    fn process(name: &str, memory: u64, cpu: f32) -> Process {
        Process { pid: 1, name: name.into(), memory, cpu }
    }

    fn sample() -> Vec<Task> {
        group(
            &[
                process("chrome.exe", 300 * MB, 1.0),
                process("Zoom.exe", 900 * MB, 0.5),
                process("chrome.exe", 200 * MB, 2.5),
                process("Álbum.exe", 10 * MB, 40.0),
                process("notepad.exe", 10 * MB, 0.0),
                process("CHROME.EXE", 100 * MB, 0.0),
            ],
            "launchtype.exe",
        )
    }

    fn sorted(sort: TaskSort) -> Vec<String> {
        let mut tasks = sample();
        sort_tasks(&mut tasks, sort);
        tasks.iter().map(|task| task.display_name().to_string()).collect()
    }

    #[test]
    fn instances_of_a_program_are_one_task_whatever_the_case() {
        let tasks = sample();
        assert_eq!(tasks.len(), 4);
        let chrome = &tasks[0];
        assert_eq!((chrome.name.as_str(), chrome.instances), ("chrome.exe", 3));
        assert_eq!(chrome.memory, 600 * MB);
        assert_eq!(chrome.cpu, 3.5);
    }

    #[test]
    fn what_the_system_needs_is_never_offered() {
        let vital = ["csrss.exe", "SVCHOST.exe", "lsass.exe", "System", "WindowServer", "launchd"];
        let processes: Vec<Process> = vital.iter().map(|name| process(name, 1, 1.0)).collect();
        assert_eq!(group(&processes, "launchtype.exe"), []);
    }

    #[test]
    fn neither_is_launchtype_nor_a_process_without_a_name() {
        let processes = [process("LaunchType.exe", 1, 1.0), process("", 1, 1.0)];
        assert_eq!(group(&processes, "launchtype.exe"), []);
    }

    #[test]
    fn sorts_most_first_and_names_alphabetically() {
        assert_eq!(sorted(TaskSort::Memory), ["Zoom", "chrome", "Álbum", "notepad"]);
        assert_eq!(sorted(TaskSort::Cpu), ["Álbum", "chrome", "Zoom", "notepad"]);
        assert_eq!(sorted(TaskSort::Name), ["Álbum", "chrome", "notepad", "Zoom"]);
        assert_eq!(sorted(TaskSort::Instances), ["chrome", "Álbum", "notepad", "Zoom"]);
    }

    /// A CPU reading that is not a number must not take the list down.
    #[test]
    fn a_broken_cpu_reading_still_sorts() {
        let mut tasks = group(&[process("a", 1, f32::NAN), process("b", 1, 1.0)], "");
        sort_tasks(&mut tasks, TaskSort::Cpu);
        assert_eq!(tasks.len(), 2);
    }

    #[test]
    fn a_row_says_what_it_is_sorted_by_first() {
        let tasks = sample();
        let chrome = &tasks[0];
        assert_eq!(chrome.label(TaskSort::Memory), "chrome, 600 MB, 3 instances");
        assert_eq!(chrome.label(TaskSort::Name), "chrome, 600 MB, 3 instances");
        assert_eq!(chrome.label(TaskSort::Cpu), "chrome, 3.5% CPU, 3 instances");
        assert_eq!(chrome.label(TaskSort::Instances), "chrome, 3 instances, 600 MB");
    }

    #[test]
    fn a_single_instance_is_not_counted_out_loud() {
        let tasks = sample();
        assert_eq!(tasks[1].label(TaskSort::Memory), "Zoom, 900 MB");
        assert_eq!(tasks[1].label(TaskSort::Instances), "Zoom, 900 MB");
    }

    #[test]
    fn only_a_trailing_exe_is_dropped_from_the_name() {
        assert_eq!(display_name("Code.EXE"), "Code");
        assert_eq!(display_name("exe.helper"), "exe.helper");
        assert_eq!(display_name(".exe"), ".exe");
        assert_eq!(display_name("Safari"), "Safari");
        assert_eq!(display_name("ñññ"), "ñññ");
    }
}
