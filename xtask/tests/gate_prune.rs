//! The gates' prune, driven through the xtask binary as a person or another
//! worker runs it: a gate with room on the disk starts at once, whatever
//! builds hold its folders, and the prunes that it leaves in the background
//! reach every folder once the builds there end.
//!
//! The gate here is `xtask test` with a scenario but no UI layer. A gate
//! makes room before it reads what to run, so this one prunes and then
//! stops with a usage error, and runs no tests. It runs in a checkout made
//! up for the test: `CARGO_MANIFEST_DIR` names that checkout's xtask
//! folder, so the gate never touches this checkout's own folders.

// Why not the CLI or the UI: no command or window runs xtask. This test drives
// the xtask binary itself, as a person or a worker runs it.
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant, SystemTime};

/// Write a file with these contents, its modification time set when one is
/// given.
fn write_at(path: &Path, contents: &str, when: Option<SystemTime>) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
    }
    fs::write(path, contents).unwrap_or_else(|e| panic!("{e}"));
    if let Some(when) = when {
        File::options()
            .write(true)
            .open(path)
            .and_then(|f| f.set_modified(when))
            .unwrap_or_else(|e| panic!("{e}"));
    }
}

/// A profile directory with two copies of serde, as cargo leaves them: the
/// newest and one built five hours before it, which the prune deletes.
/// Returns the older copy.
fn two_copies_of_serde(profile: &Path) -> PathBuf {
    let hours_ago = Some(SystemTime::now() - Duration::from_secs(5 * 60 * 60));
    for (hash, own, when) in [
        ("1111111111111111", "0b00000000000000", hours_ago),
        ("2222222222222222", "1600000000000000", None),
    ] {
        write_at(
            &profile.join(format!("deps/libserde-{hash}.rlib")),
            "",
            when,
        );
        let folder = profile.join(format!(".fingerprint/serde-{hash}"));
        write_at(&folder.join("lib-serde"), own, when);
        write_at(
            &folder.join("lib-serde.json"),
            r#"{"rustc":1,"deps":[]}"#,
            when,
        );
    }
    profile.join("deps/libserde-1111111111111111.rlib")
}

/// A target directory with a debug and an instrumented profile directory,
/// each with an older copy that the prune deletes. Returns the two.
fn target_with_two_profiles(root: &Path) -> (PathBuf, PathBuf) {
    write_at(&root.join(".rustc_info.json"), "{}", None);
    write_at(&root.join("instrumented/.rustc_info.json"), "{}", None);
    (
        two_copies_of_serde(&root.join("debug")),
        two_copies_of_serde(&root.join("instrumented/debug")),
    )
}

/// Lock a profile directory's build lock as a running cargo does, and hold
/// it until the file is dropped.
fn hold_as_a_build(profile: &Path) -> File {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(profile.join(".cargo-build-lock"))
        .unwrap_or_else(|e| panic!("{e}"));
    file.lock().unwrap_or_else(|e| panic!("{e}"));
    file
}

/// Run `xtask test` as a gate in `checkout`, building in `target`, with
/// this floor of free space.
fn gate(checkout: &Path, target: &Path, floor_gb: &str) -> (Output, Duration) {
    let started = Instant::now();
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["test", "no_such_scenario"])
        .env("CARGO_MANIFEST_DIR", checkout.join("xtask"))
        .env("CARGO_TARGET_DIR", target)
        .env("LOVELETTER_DISK_FLOOR_GB", floor_gb)
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    (output, started.elapsed())
}

/// Wait until the file holds `words`, for thirty seconds at most, and give
/// its text back.
fn says(path: &Path, words: &str) -> String {
    let by = Instant::now() + Duration::from_secs(30);
    loop {
        let text = fs::read_to_string(path).unwrap_or_default();
        if text.contains(words) {
            return text;
        }
        assert!(
            Instant::now() < by,
            "{} never said {words:?}: {text}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Wait until `path` is gone, for thirty seconds at most.
fn gone(path: &Path) {
    let by = Instant::now() + Duration::from_secs(30);
    while path.exists() {
        assert!(Instant::now() < by, "{} is still there", path.display());
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_gate_with_room_starts_at_once_and_the_background_prunes_reach_every_folder() {
    // 2026-11-08 01:16: a gate waited 46 s for target/debug and 42 s for
    // target/release, with 85 GB free against a floor of 15 GB. Later that
    // day, gates with room still took 14 to 17.5 s to start: they pruned
    // the free folders first and added up the size of the build folder.
    let checkout = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = checkout.path().join("target");
    let (in_debug, instrumented) = target_with_two_profiles(&root);
    let build = hold_as_a_build(&root.join("debug"));
    let (output, took) = gate(checkout.path(), &root, "0");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("so the gate starts at once"), "{said}");
    assert!(
        said.contains("prune: a prune in the background takes each build folder"),
        "{said}"
    );
    assert!(
        said.contains("instrumented/debug itself, so the prune there waits"),
        "{said}"
    );
    assert!(
        said.contains(&root.join("prune").display().to_string()),
        "{said}"
    );
    // The gate went on to read what to run, and refused this one.
    assert!(said.contains("scenarios belong to the UI layer"), "{said}");
    // The old gate waited up to five minutes here.
    assert!(took < Duration::from_secs(20), "{took:?}");
    // The gate has ended, so the prune of its own folder goes on.
    let own = says(&root.join("prune/instrumented-debug.log"), "freed");
    assert!(own.contains("the gate ended after"), "{own}");
    gone(&instrumented);
    let log = root.join("prune/debug.log");
    let waiting = says(&log, "waits for it to end, for at most 60 min");
    assert!(in_debug.exists(), "{waiting}");
    drop(build);
    gone(&in_debug);
    let done = says(&log, "freed");
    assert!(done.contains("is free after"), "{done}");
}

#[test]
fn a_held_folder_that_the_gate_builds_in_waits_for_the_gate_to_end() {
    // `xtask test` builds in instrumented/debug. A background prune there
    // must not hold the lock that the gate's own build waits for.
    let checkout = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = checkout.path().join("target");
    let (_, instrumented) = target_with_two_profiles(&root);
    let build = hold_as_a_build(&root.join("instrumented/debug"));
    let (output, took) = gate(checkout.path(), &root, "0");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.contains("instrumented/debug itself, so the prune there waits"),
        "{said}"
    );
    assert!(took < Duration::from_secs(20), "{took:?}");
    let log = root.join("prune/instrumented-debug.log");
    // The gate has ended, so its prune goes on to wait for the build.
    let waiting = says(&log, "waits for it to end");
    assert!(waiting.contains("the gate ended after"), "{waiting}");
    assert!(instrumented.exists());
    drop(build);
    gone(&instrumented);
    says(&log, "freed");
}

#[test]
fn a_gate_short_of_room_waits_for_the_held_folder_itself() {
    let checkout = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = checkout.path().join("target");
    let (in_debug, _) = target_with_two_profiles(&root);
    let build = hold_as_a_build(&root.join("debug"));
    let build_time = Duration::from_secs(1);
    let ends = std::thread::spawn(move || {
        std::thread::sleep(build_time);
        drop(build);
    });
    // No disk has a million gigabytes free.
    let (output, took) = gate(checkout.path(), &root, "1000000");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("under the floor of 1000000 GB"), "{said}");
    assert!(said.contains("is free after"), "{said}");
    assert!(said.contains("a gate needs 1000000 GB"), "{said}");
    assert!(took >= build_time, "{took:?}");
    assert!(!in_debug.exists());
    assert!(
        !root.join("prune").exists(),
        "nothing was left to the background"
    );
    ends.join()
        .unwrap_or_else(|_| panic!("the build thread panicked"));
}

#[test]
fn a_worktree_that_builds_in_a_shared_folder_has_its_own_xtask_folder_pruned_too() {
    // AGENTS.md since 2026-11-08: each change has a worktree of its own,
    // and CARGO_TARGET_DIR points every worktree at the main checkout's
    // target. `cargo xtask` still builds in the worktree's target/xtask,
    // which then lies outside the build folder that the gate prunes.
    let place = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let worktree = place.path().join("loveletter-change");
    let shared = place.path().join("loveletter/target");
    let (in_shared, _) = target_with_two_profiles(&shared);
    let own = worktree.join("target/xtask");
    write_at(&own.join(".rustc_info.json"), "{}", None);
    let in_own = two_copies_of_serde(&own.join("debug"));
    let (output, _) = gate(&worktree, &shared, "0");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains(&own.display().to_string()), "{said}");
    gone(&in_shared);
    gone(&in_own);
    says(&own.join("prune/debug.log"), "freed");
}

#[test]
fn a_gate_refuses_files_that_the_tree_does_not_hold_before_it_starts() {
    // A mistyped path would otherwise leave the change out of the run.
    let checkout = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let dir = checkout.path();
    write_at(&dir.join("xtask/Cargo.toml"), "", None);
    let git = |args: &[&str]| {
        let done = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(done.status.success(), "{args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "one"]);
    let root = dir.join("target");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
    for gate in ["ui-macos", "linux"] {
        let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args([gate, "--files", "no/such/folder"])
            .current_dir(dir)
            .env("CARGO_MANIFEST_DIR", dir.join("xtask"))
            .env("CARGO_TARGET_DIR", &root)
            .env("LOVELETTER_DISK_FLOOR_GB", "0")
            .output()
            .unwrap_or_else(|e| panic!("{e}"));
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{gate}: {said}");
        if gate == "ui-macos" && !cfg!(target_os = "macos") {
            continue;
        }
        assert!(
            said.contains("`no/such/folder` is neither in the working tree nor in HEAD"),
            "{gate}: {said}"
        );
    }
}

#[test]
fn an_xtask_built_below_the_checkouts_root_says_where_to_run_it() {
    // The alias reads `--target-dir target/xtask` from the current folder:
    // run from `crates/`, it builds a second xtask that no gate prunes.
    let place = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let checkout = place.path().join("checkout");
    let program = checkout.join("crates/target/xtask/debug/xtask");
    fs::create_dir_all(program.parent().unwrap_or(&checkout)).unwrap_or_else(|e| panic!("{e}"));
    fs::copy(env!("CARGO_BIN_EXE_xtask"), &program).unwrap_or_else(|e| panic!("{e}"));
    let empty = place.path().join("empty");
    let run = |program: &Path| {
        let output = Command::new(program)
            .args(["prune", "--dry-run", "--target-dir"])
            .arg(&empty)
            .env("CARGO_MANIFEST_DIR", checkout.join("xtask"))
            .output()
            .unwrap_or_else(|e| panic!("{e}"));
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    let said = run(&program);
    assert!(
        said.contains("run `cargo xtask` from the checkout's root"),
        "{said}"
    );
    // Built where the alias builds it from the root, it says nothing.
    let at_root = checkout.join("target/xtask/debug/xtask");
    fs::create_dir_all(at_root.parent().unwrap_or(&checkout)).unwrap_or_else(|e| panic!("{e}"));
    fs::copy(env!("CARGO_BIN_EXE_xtask"), &at_root).unwrap_or_else(|e| panic!("{e}"));
    let said = run(&at_root);
    assert!(!said.contains("from the checkout's root"), "{said}");
}
