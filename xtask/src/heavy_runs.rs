//! The heavy runs on this machine: the test gates, the runs in the
//! container and the VMs, and the coverage runs. Each one leaves a note in
//! the temp folder while it lives. At its start it says which others run
//! and how loaded the machine is.
//!
//! Two such runs side by side can starve each other of cores. On
//! 2026-11-16 a Windows VM build beside the container's coverage run
//! pushed the Mac to a load of 70 on 10 cores. Waits timed out and tests
//! failed for lack of a core, and nothing said that the other run was
//! there (item 372).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A heavy run's note, which goes away when the value is dropped.
pub struct HeavyRun {
    note: PathBuf,
}

impl Drop for HeavyRun {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.note);
    }
}

fn folder() -> PathBuf {
    std::env::temp_dir().join("loveletter-heavy-runs")
}

/// The first number of a load report: `{ 30.24 28.60 35.79 }` from macOS's
/// `sysctl -n vm.loadavg`, or `30.24 28.60 35.79 3/412 9876` from Linux's
/// `/proc/loadavg`. It is the load over the last minute.
pub fn first_load(text: &str) -> Option<f64> {
    text.split_whitespace()
        .find_map(|word| word.parse::<f64>().ok())
}

fn load_now() -> Option<f64> {
    if let Ok(text) = std::fs::read_to_string("/proc/loadavg") {
        return first_load(&text);
    }
    let out = std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .ok()?;
    first_load(&String::from_utf8_lossy(&out.stdout))
}

/// Whether the process `pid` is still there. Signal 0 asks only that.
fn answers(pid: &str) -> bool {
    std::process::Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// The other heavy runs that have a note in `folder`, each as its command
/// and how long it has run. A note whose process is gone is deleted.
fn others(folder: &Path) -> Vec<String> {
    let mut others = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let Some(pid) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !answers(pid) {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let what = std::fs::read_to_string(&path).unwrap_or_default();
        let minutes = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| SystemTime::now().duration_since(at).ok())
            .map_or(0, |age| age.as_secs() / 60);
        others.push(format!("`{}` for {minutes} min", what.trim()));
    }
    others.sort();
    others
}

/// The line that a heavy run says at its start: the load, the cores, the
/// other heavy runs, and a warning when the load is past twice the cores.
pub fn describe(others: &[String], load: Option<f64>, cores: usize) -> String {
    let mut line = match load {
        Some(load) => format!("--- this machine: a load of {load:.0} on {cores} cores"),
        None => format!("--- this machine: {cores} cores"),
    };
    if others.is_empty() {
        line.push_str("; no other heavy run");
    } else {
        line.push_str(&format!("; also running: {}", others.join(", ")));
    }
    if load.is_some_and(|load| load > 2.0 * cores as f64) {
        line.push_str(
            ". Waits may run out for lack of a core now; a test that fails may pass when it runs alone",
        );
    }
    line
}

/// Note this run as a heavy one, and say what else runs and how loaded the
/// machine is. The note stays until the value that comes back is dropped.
pub fn begin() -> HeavyRun {
    let folder = folder();
    let _ = std::fs::create_dir_all(&folder);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    eprintln!("{}", describe(&others(&folder), load_now(), cores));
    let what = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let note = folder.join(format!("{}.txt", std::process::id()));
    let _ = std::fs::write(&note, format!("cargo xtask {what}\n"));
    HeavyRun { note }
}

// Why not the CLI or the UI: no command or window runs xtask, and the line
// depends on the load and the other runs of the moment, which a test of the
// whole command cannot set.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_load_is_read_from_either_system() {
        assert_eq!(first_load("{ 30.24 28.60 35.79 }"), Some(30.24));
        assert_eq!(first_load("30.24 28.60 35.79 3/412 9876\n"), Some(30.24));
        assert_eq!(first_load(""), None);
    }

    #[test]
    fn the_line_names_the_other_runs_and_warns_only_past_twice_the_cores() {
        assert_eq!(
            describe(&[], Some(3.2), 10),
            "--- this machine: a load of 3 on 10 cores; no other heavy run"
        );
        let busy = describe(&["`cargo xtask linux` for 40 min".into()], Some(70.0), 10);
        assert!(
            busy.contains("also running: `cargo xtask linux` for 40 min"),
            "{busy}"
        );
        assert!(busy.contains("lack of a core"), "{busy}");
        assert!(!describe(&[], Some(20.0), 10).contains("lack of a core"));
        assert_eq!(
            describe(&[], None, 4),
            "--- this machine: 4 cores; no other heavy run"
        );
    }
}
