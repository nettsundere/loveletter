//! Whether macOS holds the program that runs a VM at its lowest priority
//! while it favours another program.
//!
//! On 2026-11-25 one program ran at priority 97, and the system held UTM, its
//! QEMU and Docker Desktop at priority 4, where 31 or more is usual. QEMU
//! got about 40% of one core, Windows did not answer over SSH, and the run
//! learned it from a timeout 15 minutes later, twice (item 506).
//!
//! Priority 4 alone proves nothing. macOS also puts a program there when
//! App Nap holds it, and many idle helpers stand there all day. So the run
//! calls a VM's program held down only when a second fact agrees: another
//! program stands far above every ordinary one and uses the processor. A
//! person's programs stand at 47 or below, and the window server at 79.

use std::time::Duration;

/// How long the VM's program runs before its priority is read. Its first
/// seconds say nothing: the system sets the priority once the program works.
pub const READ_AFTER: Duration = Duration::from_secs(30);

/// At this priority or below, the system holds a program down.
const HELD_AT: i32 = 4;

/// From this priority on, the system favours a program over every ordinary
/// one. The window server stands at 79.
const FAVOURED_FROM: i32 = 80;

/// A favoured program counts only when it uses at least this share of one
/// core, in percent. `watchdogd` stands at priority 97 all day and uses
/// nothing.
const FAVOURED_USES: f64 = 10.0;

/// The system's own programs live under these folders. They are not what a
/// person started, and a run does not name them as the cause.
const SYSTEM_FOLDERS: [&str; 5] = ["/System/", "/usr/", "/sbin/", "/bin/", "/Library/Apple/"];

/// One line of `ps -axo pri=,pcpu=,comm=`.
#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pub priority: i32,
    /// Its share of one core, in percent.
    pub uses: f64,
    /// The path of the program.
    pub path: String,
}

impl Process {
    /// The program's name: the last part of its path.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// The processes that `ps -axo pri=,pcpu=,comm=` lists. A line that does
/// not start with two numbers is left out. A path may hold spaces
/// (`Docker Desktop`), so it is the rest of the line.
pub fn processes(ps: &str) -> Vec<Process> {
    ps.lines()
        .filter_map(|line| {
            let line = line.trim();
            let (priority, rest) = line.split_once(char::is_whitespace)?;
            let (uses, path) = rest.trim_start().split_once(char::is_whitespace)?;
            Some(Process {
                priority: priority.parse().ok()?,
                uses: uses.parse().ok()?,
                path: path.trim().to_owned(),
            })
        })
        .collect()
}

/// A VM's program that the system holds down, and the program that it
/// favours.
#[derive(Debug, Clone, PartialEq)]
pub struct HeldDown {
    pub host_priority: i32,
    pub favoured: String,
    pub favoured_priority: i32,
}

/// Whether the system holds a VM's program down, from the text of
/// `ps -axo pri=,pcpu=,comm=`. `hosts` names the programs that may run the
/// VM, the one that does the work first; the first name that a process
/// carries decides, and of several such processes the busiest. `None` when
/// that process stands above priority 4, when no process carries a name,
/// or when the system favours no program: then priority 4 is App Nap or an
/// idle program, and the VM may still answer.
pub fn held_down(ps: &str, hosts: &[&str]) -> Option<HeldDown> {
    let all = processes(ps);
    let host = hosts.iter().find_map(|name| {
        all.iter()
            .filter(|p| p.name() == *name)
            .max_by(|a, b| a.uses.total_cmp(&b.uses))
    })?;
    if host.priority > HELD_AT {
        return None;
    }
    let favoured = all
        .iter()
        .filter(|p| p.priority >= FAVOURED_FROM && p.uses >= FAVOURED_USES)
        .filter(|p| {
            !SYSTEM_FOLDERS
                .iter()
                .any(|folder| p.path.starts_with(folder))
        })
        .max_by(|a, b| a.priority.cmp(&b.priority).then(a.uses.total_cmp(&b.uses)))?;
    Some(HeldDown {
        host_priority: host.priority,
        favoured: favoured.name().to_owned(),
        favoured_priority: favoured.priority,
    })
}

impl HeldDown {
    /// The two facts in one clause: "`Renderer` runs at priority 97
    /// and the system holds UTM's QEMU at 4".
    pub fn facts(&self, host: &str) -> String {
        format!(
            "`{}` runs at priority {} and the system holds {host} at {}",
            self.favoured, self.favoured_priority, self.host_priority
        )
    }

    /// What a stage says when it stops for this: the facts, what would
    /// happen, and the command for later.
    pub fn stops(&self, host: &str, would_not: &str, again: &str) -> String {
        format!(
            "{}: {would_not}. Run `{again}` when `{}` has ended",
            self.facts(host),
            self.favoured
        )
    }
}

/// What `ps` says of every process now, or `None` when it could not run.
pub fn ps_now() -> Option<String> {
    let out = std::process::Command::new("ps")
        .args(["-axo", "pri=,pcpu=,comm="])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Read the processes now and say whether the system holds one of `hosts`
/// down.
pub fn held_down_now(hosts: &[&str]) -> Option<HeldDown> {
    held_down(&ps_now()?, hosts)
}

// Why not the CLI or the UI: no command or window runs xtask, and a test of
// the whole command would need a VM and a program that the system favours.
// This function decides from the text that `ps` printed.
#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;

    /// UTM's two programs that run a VM, the one that does the work first.
    const UTM: [&str; 2] = ["QEMULauncher", "UTM"];

    /// A Mac as on 2026-11-25, 03:30: one program at priority 97, and UTM, its
    /// QEMU and Docker Desktop at 4.
    const FAVOURED: &str = "\
 97   0.0 /usr/libexec/watchdogd
 79   3.6 /System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer
 97 312.4 /Applications/Renderer.app/Contents/MacOS/Renderer
  4   0.3 /Applications/UTM.app/Contents/MacOS/UTM
  4  40.2 /Applications/UTM.app/Contents/XPCServices/QEMUHelper.xpc/Contents/MacOS/QEMULauncher.app/Contents/MacOS/QEMULauncher
  4   1.0 /Applications/Docker.app/Contents/MacOS/Docker Desktop.app/Contents/MacOS/Docker Desktop
 47   0.3 /System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal
";

    #[test]
    fn a_line_of_ps_gives_the_priority_the_share_and_the_path_with_its_spaces() {
        let all = processes(FAVOURED);
        assert_eq!(all.len(), 7);
        assert_eq!(all[5].priority, 4);
        assert_eq!(all[5].uses, 1.0);
        assert_eq!(all[5].name(), "Docker Desktop");
        assert_eq!(all[2].name(), "Renderer");
        assert!(processes("PRI %CPU COMM\n\n  x 1.0 /bin/sh\n").is_empty());
    }

    #[test]
    fn the_night_of_the_game_names_the_game_and_the_held_qemu() {
        let held = held_down(FAVOURED, &UTM).expect("held down");
        assert_eq!(
            held,
            HeldDown {
                host_priority: 4,
                favoured: "Renderer".to_owned(),
                favoured_priority: 97,
            }
        );
        assert_eq!(
            held.stops(
                "UTM's QEMU",
                "the Windows VM would not answer, and its layers would not run",
                "cargo xtask coverage --platform windows"
            ),
            "`Renderer` runs at priority 97 and the system holds UTM's QEMU at 4: the Windows VM would not answer, and its layers would not run. Run `cargo xtask coverage --platform windows` when `Renderer` has ended"
        );
        let docker = held_down(FAVOURED, &["Docker Desktop"]).expect("held down");
        assert_eq!(docker.favoured, "Renderer");
    }

    #[test]
    fn priority_4_without_a_favoured_program_is_app_nap_or_idleness() {
        // The same Mac without that program: UTM under App Nap. `watchdogd`
        // stands at 97 and uses nothing; the window server is the system's.
        let napped: String = FAVOURED
            .lines()
            .filter(|line| !line.contains("Renderer"))
            .map(|line| format!("{line}\n"))
            .collect();
        assert_eq!(held_down(&napped, &UTM), None);
        // A system program that is busy at a high priority is no cause.
        let busy_system = format!("{napped} 97  55.0 /usr/libexec/watchdogd\n");
        assert_eq!(held_down(&busy_system, &UTM), None);
        // A favoured program that idles is not
        // counted either: below a tenth of a core.
        let idle =
            format!("{napped} 97   2.0 /Applications/Renderer.app/Contents/MacOS/Renderer\n");
        assert_eq!(held_down(&idle, &UTM), None);
    }

    #[test]
    fn a_vm_at_its_usual_priority_is_not_held_whatever_else_runs() {
        let usual = FAVOURED.replace("  4  40.2 /Applications/UTM", " 31 480.0 /Applications/UTM");
        assert_eq!(held_down(&usual, &UTM), None);
        // The program that does the work decides: UTM's window at 4 beside
        // a QEMU at 31 is App Nap of the window alone.
        assert!(usual.contains("  4   0.3 /Applications/UTM.app/Contents/MacOS/UTM"));
    }

    #[test]
    fn no_process_of_the_host_gives_no_verdict() {
        assert_eq!(held_down(FAVOURED, &["loveletter-run-vm"]), None);
        assert_eq!(held_down("", &UTM), None);
    }

    #[test]
    fn without_qemu_the_app_itself_decides() {
        let no_qemu: String = FAVOURED
            .lines()
            .filter(|line| !line.contains("QEMULauncher"))
            .map(|line| format!("{line}\n"))
            .collect();
        assert_eq!(
            held_down(&no_qemu, &UTM).map(|held| held.host_priority),
            Some(4)
        );
    }
}
