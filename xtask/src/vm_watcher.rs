//! The program that watches a Windows VM which a run left up, and where it
//! is kept. The watcher outlives the run that starts it, so it does not run
//! from a checkout: on 2026-11-26 a watcher ran for nine hours from the
//! build folder of a worktree that had been removed, by the rules of a
//! branch that no longer existed.
//!
//! Each run puts a copy of its own xtask into one folder of the cache, and
//! starts the watcher from the newest copy there. The name of a copy holds
//! its stamp: the time at which the xtask was built, in nanoseconds
//! (`xtask-<stamp>`). So a watcher knows its own build from its name, and
//! one look at the folder tells it whether a newer build has come.
//!
//! The watcher that holds the lock writes its stamp into the lock's file. A
//! watcher that starts while another holds the lock reads it there: it
//! leaves when the holder is as new as itself, and waits for the lock when
//! the holder is older. The older one leaves at its next look, because it
//! finds the newer copy in the folder.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result};

/// The start of a copy's name; its stamp follows.
const NAME: &str = "xtask-";

/// Where the copies are kept: `vm-watcher`, beside the gates' copies of
/// the tree.
pub fn place() -> Result<PathBuf> {
    let copies = crate::snapshot::place()?;
    Ok(copies
        .parent()
        .context("the cache folder has no parent")?
        .join("vm-watcher"))
}

/// When the program at `path` was built: the time of its file's last
/// change, in nanoseconds.
fn built(path: &Path) -> Option<u128> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_nanos())
}

/// The stamp in the name of a copy.
fn stamp_in_name(path: &Path) -> Option<u128> {
    path.file_name()?.to_str()?.strip_prefix(NAME)?.parse().ok()
}

/// The stamp of the program at `path`: the one in its name when it is a
/// copy in the cache, else the time at which its file was built (a watcher
/// that a person starts from a checkout).
pub fn stamp_of(path: &Path) -> Option<u128> {
    stamp_in_name(path).or_else(|| built(path))
}

/// The newest copy in `place`, with its stamp.
fn newest(place: &Path) -> Option<(u128, PathBuf)> {
    std::fs::read_dir(place)
        .ok()?
        .flatten()
        .filter_map(|entry| Some((stamp_in_name(&entry.path())?, entry.path())))
        .max_by_key(|(stamp, _)| *stamp)
}

/// Whether `place` holds a copy of a newer build than `own`.
pub fn newer_came(place: &Path, own: u128) -> bool {
    newest(place).is_some_and(|(stamp, _)| stamp > own)
}

/// Put a copy of the program at `own` into `place`, unless the folder
/// already holds a copy of that build or of a newer one. Return the newest
/// copy, which is the one to start. The older copies are deleted: a watcher
/// that still runs from one keeps running, and leaves at its next look.
pub fn put(own: &Path, place: &Path) -> Result<PathBuf> {
    let stamp = built(own).with_context(|| format!("read when {} was built", own.display()))?;
    if let Some((held, copy)) = newest(place)
        && held >= stamp
    {
        return Ok(copy);
    }
    std::fs::create_dir_all(place).with_context(|| format!("create {}", place.display()))?;
    // Copied under another name and then renamed, so that no run starts a
    // half-written program.
    let copy = place.join(format!("{NAME}{stamp}"));
    let partial = place.join(format!(".{NAME}{stamp}.{}", std::process::id()));
    std::fs::copy(own, &partial)
        .with_context(|| format!("copy {} to {}", own.display(), partial.display()))?;
    std::fs::rename(&partial, &copy).with_context(|| format!("name {}", copy.display()))?;
    for entry in std::fs::read_dir(place).into_iter().flatten().flatten() {
        if stamp_in_name(&entry.path()).is_some_and(|other| other < stamp) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(copy)
}

/// The stamp that the watcher which holds `lock` wrote into it. None for a
/// watcher of a build that wrote none.
pub fn holder(lock: &Path) -> Option<u128> {
    std::fs::read_to_string(lock).ok()?.trim().parse().ok()
}

/// Write the stamp of the watcher that holds `lock` into it, or nothing
/// when that watcher leaves.
pub fn sign(lock: &Path, stamp: Option<u128>) {
    // A stamp that cannot be written costs a later watcher a wait, no more.
    let _ = std::fs::write(lock, stamp.map(|s| s.to_string()).unwrap_or_default());
}

/// Whether a watcher of the build `own` leaves the VM to the watcher that
/// holds the lock: when that one is of the same build or of a newer one.
pub fn leaves_it_to(holder: Option<u128>, own: u128) -> bool {
    holder.is_some_and(|holder| holder >= own)
}

// Why not the CLI or the UI: no command or window runs xtask, and the
// watcher itself needs the Windows VM in UTM. These tests read the folder of
// copies and the lock's file, which are plain files.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    /// A program file in a checkout's build folder, built at `seconds`.
    fn program(checkout: &Path, text: &str, seconds: u64) -> PathBuf {
        let folder = checkout.join("target/xtask/debug");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("xtask");
        std::fs::write(&path, text).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
        path
    }

    fn copies(place: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(place)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    // Item 515: the watcher ran from the worktree that started it, and went
    // on after `git worktree remove` had deleted its program.
    #[test]
    fn the_watcher_runs_from_a_copy_that_outlives_the_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join("cache/vm-watcher");
        let worktree = dir.path().join("loveletter-first-change");
        let copy = put(&program(&worktree, "first", 100), &place).unwrap();
        assert_eq!(copy, place.join("xtask-100000000000"));
        assert_eq!(stamp_of(&copy), Some(100_000_000_000));
        std::fs::remove_dir_all(&worktree).unwrap();
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "first");
    }

    #[test]
    fn a_newer_build_replaces_the_copy_and_an_older_one_starts_the_newer() {
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join("cache/vm-watcher");
        let first = program(&dir.path().join("first"), "first", 100);
        let second = program(&dir.path().join("second"), "second", 200);
        let old = put(&first, &place).unwrap();
        let old_stamp = stamp_of(&old).unwrap();
        assert!(!newer_came(&place, old_stamp));
        // A run of a newer build: its copy takes the place of the old one,
        // and the watcher of the old build learns it from the folder.
        let new = put(&second, &place).unwrap();
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "second");
        assert_eq!(copies(&place), ["xtask-200000000000"]);
        assert!(newer_came(&place, old_stamp));
        // A later run of the old build starts the newer watcher, and one of
        // the same build adds no second copy.
        assert_eq!(put(&first, &place).unwrap(), new);
        assert_eq!(put(&second, &place).unwrap(), new);
        assert_eq!(copies(&place), ["xtask-200000000000"]);
        assert!(!newer_came(&place, stamp_of(&new).unwrap()));
    }

    #[test]
    fn a_starting_watcher_leaves_the_vm_to_one_as_new_and_waits_for_an_older_one() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("idle-watch.lock");
        // No watcher has written a stamp: one of a build before the stamps
        // may hold the lock.
        assert_eq!(holder(&lock), None);
        assert!(!leaves_it_to(holder(&lock), 200));
        sign(&lock, Some(200));
        assert!(leaves_it_to(holder(&lock), 200));
        assert!(leaves_it_to(holder(&lock), 100));
        assert!(!leaves_it_to(holder(&lock), 300));
        // A watcher that leaves takes its stamp away.
        sign(&lock, None);
        assert_eq!(holder(&lock), None);
    }

    #[test]
    fn a_program_in_a_checkout_has_the_stamp_of_its_build() {
        let dir = tempfile::tempdir().unwrap();
        let own = program(dir.path(), "own", 7);
        assert_eq!(stamp_of(&own), Some(7_000_000_000));
        assert_eq!(stamp_of(&dir.path().join("missing")), None);
    }
}
