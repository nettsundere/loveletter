//! Fonts that the tests start from, made once per test run and then copied: a
//! template font with its placeholders derived, a joined hand, a Han set.
//! Making one takes the CLI several seconds (`font new` on cjk-basic draws
//! 1,657 glyphs; `glyph derive --all` on latin-cursive draws 1,500). About
//! three hundred tests start from fewer than fifty such fonts. A copy takes
//! milliseconds, and the test owns it as fully as one that it made itself.
//! The CLI binary makes the fixture, as a test would make it. The copy is
//! byte for byte the same package, history included, so nothing that a test
//! could observe differs.
//!
//! A fixture is made with a config directory of its own, so it never enters
//! the recent list of a module's config directory. A test that checks the
//! reply of `font new`, its entry in the history or the recent list runs
//! `font new` itself.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use assert_cmd::Command;

/// The CLI with the test run's own config directory.
fn loveletter() -> Command {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

/// Where the fixtures live for this test run: a folder of its own in a
/// folder that all runs share.
///
/// A static is never dropped, so a run cannot delete its own folder when it
/// ends. Instead each run holds a lock on a file beside its folder until the
/// process exits, and the operating system releases the lock then. The next
/// run deletes every folder whose lock it can take, because the run that
/// made that folder has ended.
fn home() -> &'static Path {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let root = std::env::temp_dir().join("loveletter-cli-fixtures");
        std::fs::create_dir_all(&root).expect("the fixtures folder");
        delete_ended_runs(&root);
        let (file, lock_path) = tempfile::Builder::new()
            .prefix("run-")
            .suffix(".lock")
            .tempfile_in(&root)
            .expect("a lock file for this run")
            .keep()
            .expect("keep the lock file");
        // The lock lives as long as the process, so it is leaked on purpose.
        let lock = Box::leak(Box::new(fd_lock::RwLock::new(file)));
        std::mem::forget(lock.try_write().expect("lock this run's file"));
        let dir = lock_path.with_extension("");
        std::fs::create_dir_all(&dir).expect("this run's fixtures folder");
        dir
    })
}

/// Delete the fixtures of every run in `root` that has ended.
fn delete_ended_runs(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.extension().is_none_or(|e| e != "lock") {
            continue;
        }
        let Ok(file) = std::fs::OpenOptions::new().write(true).open(&path) else {
            continue;
        };
        let mut lock = fd_lock::RwLock::new(file);
        if let Ok(ended) = lock.try_write() {
            let _ = std::fs::remove_dir_all(path.with_extension(""));
            let _ = std::fs::remove_file(&path);
            drop(ended);
        }
    }
}

/// Where each fixture is, keyed by the commands that make it. Each key has
/// a slot of its own, so that a test that waits for one fixture never waits
/// for the making of another.
fn slot(key: String) -> Arc<OnceLock<PathBuf>> {
    static MADE: OnceLock<Mutex<BTreeMap<String, Arc<OnceLock<PathBuf>>>>> = OnceLock::new();
    let mut made = MADE
        .get_or_init(|| Mutex::new(BTreeMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    made.entry(key).or_default().clone()
}

/// The fixture that `new_args` and `steps` make. The first test that asks
/// for it makes it, and the tests that ask for it meanwhile wait for that.
/// A fixture starts from a copy of the fixture without its last step, so
/// that the fonts of one template share the making of what they share.
fn made(new_args: &[&str], steps: &[&[&str]]) -> PathBuf {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    slot(format!("{new_args:?}|{steps:?}"))
        .get_or_init(|| {
            let dir = home().join(format!("f{}", COUNT.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&dir).expect("fixture dir");
            let Some((last, before)) = steps.split_last() else {
                let out = loveletter()
                    .args(["font", "new"])
                    .arg(&dir)
                    .args(new_args)
                    .output()
                    .expect("the CLI runs");
                assert!(
                    out.status.success(),
                    "fixture font new {new_args:?} failed: {}",
                    String::from_utf8_lossy(&out.stdout)
                );
                return dir;
            };
            copy_tree(&made(new_args, before), &dir);
            let out = loveletter()
                .arg("--font")
                .arg(designspace_in(&dir))
                .args(*last)
                .output()
                .expect("the CLI runs");
            assert!(
                out.status.success(),
                "fixture step {last:?} failed: {}",
                String::from_utf8_lossy(&out.stdout)
            );
            dir
        })
        .clone()
}

/// A font that `font new` makes with `new_args` (`--family`, `--template`
/// and the rest) in a directory of its own. Each of `steps` then runs on it
/// (`["glyph", "derive", "--all"]`). The test gets a copy that it owns: the
/// directory, and the designspace in it.
pub(crate) fn font(new_args: &[&str], steps: &[&[&str]]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("temp font dir");
    let ds = font_into(dir.path(), new_args, steps);
    (dir, ds)
}

/// [`font`], copied into `dir`, which the test owns. `font new` makes `dir`
/// when it does not exist, and so does this.
pub(crate) fn font_into(dir: &Path, new_args: &[&str], steps: &[&[&str]]) -> PathBuf {
    let source = made(new_args, steps);
    std::fs::create_dir_all(dir).expect("the font dir");
    copy_tree(&source, dir);
    dir.join(designspace_in(&source).file_name().expect("a file name"))
}

/// The one designspace in `dir`.
fn designspace_in(dir: &Path) -> PathBuf {
    std::fs::read_dir(dir)
        .expect("read the font dir")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "designspace"))
        .expect("a designspace in the font dir")
}

/// Copy `from`'s files and directories into `to`, which exists.
fn copy_tree(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).expect("read the fixture").flatten() {
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            std::fs::create_dir_all(&target).expect("copy a dir");
            copy_tree(&path, &target);
        } else {
            std::fs::copy(&path, &target).expect("copy a file");
        }
    }
}

/// The source's name for each glyph that the built font names otherwise.
/// A glyph whose name PostScript refuses (`a-cy`) is built as `uni0430`;
/// the UFO's `public.postscriptNames` beside `at` carries the map, and a
/// test that reads the built file through another engine maps its names
/// back before comparing them with the CLI's replies.
pub fn built_to_source(at: &Path) -> std::collections::BTreeMap<String, String> {
    let mut dir = if at.is_dir() {
        at
    } else {
        at.parent().unwrap_or(at)
    };
    let lib = loop {
        let found = std::fs::read_dir(dir).ok().and_then(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e == "ufo"))
                .map(|ufo| ufo.join("lib.plist"))
        });
        match found {
            Some(lib) => break lib,
            None => match dir.parent() {
                Some(parent) if parent != dir => dir = parent,
                _ => return Default::default(),
            },
        }
    };
    let Ok(lib) = plist::Value::from_file(&lib) else {
        return Default::default();
    };
    lib.as_dictionary()
        .and_then(|d| d.get("public.postscriptNames"))
        .and_then(plist::Value::as_dictionary)
        .map(|names| {
            names
                .iter()
                .filter_map(|(source, built)| {
                    built.as_string().map(|b| (b.to_owned(), source.clone()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `name` as the source calls it, when the built font names it otherwise.
pub fn source_name(names: &std::collections::BTreeMap<String, String>, name: &str) -> String {
    names.get(name).cloned().unwrap_or_else(|| name.to_owned())
}
