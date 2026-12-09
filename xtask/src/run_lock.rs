//! A lock that one run holds on something that two runs must not share (a
//! copy of the tree, a virtual machine), and that tells a waiting run who
//! holds it.
//!
//! The lock is a file lock, which the system releases when its holder ends,
//! however it ends. A file lock names nobody, so the holder writes a note
//! beside it: its process, its checkout, and by the note's own time when it
//! started. A run that has to wait prints that note. Without it, a run of
//! another session held this one for an hour, and nothing said which run it
//! was.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};

fn note_path(lock: &Path) -> PathBuf {
    let mut name = lock.file_name().unwrap_or_default().to_os_string();
    name.push(".holder");
    lock.with_file_name(name)
}

/// What the note beside `lock` says about its holder, in words: the
/// process, where it was started, how long ago, and whether that process
/// still answers. Empty when there is no note.
fn holder(lock: &Path) -> String {
    let note = note_path(lock);
    let Ok(text) = std::fs::read_to_string(&note) else {
        return String::new();
    };
    let mut lines = text.lines();
    let (pid, checkout) = (
        lines.next().unwrap_or_default(),
        lines.next().unwrap_or_default(),
    );
    let minutes = std::fs::metadata(&note)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| SystemTime::now().duration_since(at).ok())
        .map(|age| age.as_secs() / 60);
    let since = minutes.map_or_else(String::new, |m| format!(", started {m} min ago"));
    // Signal 0 asks only whether the process is there.
    let answers = std::process::Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let gone = if answers {
        ""
    } else {
        "; that process no longer answers, so a program that it started holds the lock"
    };
    format!(" It is held by process {pid}, run from {checkout}{since}{gone}.")
}

/// Open the file that carries the lock at `lock`, and make it first when
/// no run has taken the lock yet.
fn open(lock: &Path) -> Result<File> {
    // Opened without truncating: the file only carries the lock.
    std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(lock)
        .with_context(|| format!("create {}", lock.display()))
}

/// Write the note that names this run as the holder of `lock`. It replaces
/// the note of the holder before, whose lock the system has released.
fn write_note(lock: &Path) {
    let checkout = std::env::current_dir()
        .map(|d| d.display().to_string())
        .unwrap_or_default();
    // A note that cannot be written costs the next waiter a name, no more.
    let _ = std::fs::write(
        note_path(lock),
        format!("{}\n{checkout}\n", std::process::id()),
    );
}

/// Take the lock at `lock`, waiting while another run holds it. A run that
/// waits says `waiting` (who waits for what) and who holds the lock. The
/// lock is held until the file that comes back is dropped.
pub fn take(lock: &Path, waiting: &str) -> Result<File> {
    let file = open(lock)?;
    if file.try_lock().is_err() {
        eprintln!("{waiting}.{}", holder(lock));
        file.lock()
            .with_context(|| format!("wait for {}", lock.display()))?;
    }
    write_note(lock);
    Ok(file)
}

/// How often a run that waits for its turn asks whether the lock is free.
const ASKS_EVERY: Duration = Duration::from_millis(500);

/// The line of a run that has waited `waited` for a lock: `waiting` (who
/// waits for what), for how long so far, and `holder` (who holds the lock,
/// as [`holder`] says it).
pub fn waiting_line(waiting: &str, waited: Duration, holder: &str) -> String {
    let so_far = match waited.as_secs() / 60 {
        0 => String::new(),
        minutes => format!(", {minutes} min so far"),
    };
    format!("{waiting}{so_far}.{holder}")
}

/// [`take`] for a lock that a run may hold for a quarter of an hour: a run
/// that waits says its line when it starts to wait and again every `every`,
/// each time with how long it has waited and who holds the lock now. A run
/// that said one line and then nothing for ten minutes read as a run that
/// hung. `say` gets each line.
///
/// The system releases the lock when its holder ends, however it ends, so
/// a run takes over the lock of a holder that died as soon as it asks.
pub fn take_in_turn(
    lock: &Path,
    waiting: &str,
    every: Duration,
    mut say: impl FnMut(&str),
) -> Result<File> {
    let file = open(lock)?;
    let started = Instant::now();
    let mut said = None;
    while file.try_lock().is_err() {
        let waited = started.elapsed();
        let due = waited.as_millis() / every.as_millis().max(1);
        if said != Some(due) {
            said = Some(due);
            say(&waiting_line(waiting, waited, &holder(lock)));
        }
        std::thread::sleep(ASKS_EVERY.min(every));
    }
    write_note(lock);
    Ok(file)
}

/// Whether a run holds the lock at `lock` now. A lock that nobody ever took
/// has no file and is not held.
pub fn held(lock: &Path) -> bool {
    File::open(lock).is_ok_and(|file| file.try_lock().is_err())
}

// Why not the CLI or the UI: the lock guards xtask's own runs against each
// other; no command of the product takes it, and two real gates to prove
// the message would take hours.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_run_can_name_the_holder() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("vm.lock");
        assert_eq!(holder(&lock), "", "no note before the first run");
        let holder_file = take(&lock, "test: waiting").unwrap();
        let said = holder(&lock);
        assert!(
            said.contains(&format!("process {}", std::process::id())),
            "{said}"
        );
        assert!(said.contains("started 0 min ago"), "{said}");
        assert!(!said.contains("no longer answers"), "{said}");
        // A second file on the same lock cannot take it while the first holds it.
        let other = File::open(&lock).unwrap();
        assert!(other.try_lock().is_err());
        assert!(held(&lock), "a lock that a run holds is said to be held");
        drop(holder_file);
        // Another test that starts a program at this moment gives the new
        // process a copy of the lock's file until that program is loaded, so
        // the lock can stay taken for an instant after the drop.
        let freed = (0..200).any(|_| {
            other.try_lock().is_ok() || {
                std::thread::sleep(std::time::Duration::from_millis(10));
                false
            }
        });
        assert!(freed, "the lock is free once its holder is dropped");
        // Unlocking frees the lock for every copy of the file at once. A
        // drop alone would leave it taken while a program that another test
        // starts still holds a copy.
        other.unlock().unwrap();
        drop(other);
        assert!(!held(&lock));
        assert!(!held(&dir.path().join("never-taken.lock")));
    }

    #[test]
    fn a_holder_that_is_gone_is_said_to_be_gone() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("vm.lock");
        // No process has this number.
        std::fs::write(note_path(&lock), "4194999\n/somewhere\n").unwrap();
        let said = holder(&lock);
        assert!(said.contains("no longer answers"), "{said}");
        assert!(said.contains("/somewhere"), "{said}");
    }

    #[test]
    fn a_run_that_waits_says_for_how_long_and_takes_its_turn() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("suite.lock");
        let first = take_in_turn(&lock, "first: waiting", Duration::from_secs(60), |line| {
            panic!("the first run waits for nobody, and said: {line}")
        })
        .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            first.unlock().unwrap();
        });
        let mut lines = Vec::new();
        let second = take_in_turn(
            &lock,
            "second: waiting for the first",
            Duration::from_millis(100),
            |line| lines.push(line.to_owned()),
        )
        .unwrap();
        release.join().unwrap();
        // One line at the start of the wait, and more while it lasts.
        assert!(lines.len() >= 2, "{lines:?}");
        assert!(
            lines[0].starts_with(&format!(
                "second: waiting for the first. It is held by process {}",
                std::process::id()
            )),
            "{lines:?}"
        );
        // The second run holds the lock now, and its note says so.
        assert!(held(&lock));
        second.unlock().unwrap();
    }

    #[test]
    fn the_waiting_line_counts_the_minutes() {
        let held = " It is held by process 7, run from /somewhere, started 3 min ago.";
        assert_eq!(
            waiting_line("suite: waiting", Duration::from_secs(20), held),
            "suite: waiting. It is held by process 7, run from /somewhere, started 3 min ago."
        );
        assert_eq!(
            waiting_line("suite: waiting", Duration::from_secs(185), ""),
            "suite: waiting, 3 min so far."
        );
    }

    #[test]
    fn the_lock_of_a_holder_that_died_is_taken_over_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("suite.lock");
        // What a run that was killed leaves: the lock's file, which the
        // system has released, and a note that names a process that is gone.
        std::fs::write(&lock, "").unwrap();
        std::fs::write(note_path(&lock), "4194999\n/somewhere\n").unwrap();
        let taken = take_in_turn(&lock, "next: waiting", Duration::from_secs(60), |line| {
            panic!("nobody holds the lock, and the run said: {line}")
        })
        .unwrap();
        let said = holder(&lock);
        assert!(
            said.contains(&format!("process {}", std::process::id())),
            "{said}"
        );
        assert!(!said.contains("no longer answers"), "{said}");
        taken.unlock().unwrap();
    }
}
