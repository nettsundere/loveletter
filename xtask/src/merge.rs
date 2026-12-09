//! `cargo xtask merge <branch>`: the checks that a change must pass as it
//! will stand on `main`, then the fast-forward merge.
//!
//! Each worker runs their own gate in their worktree. But the tree that
//! reaches `main` is the one after the last rebase, and nothing checked that
//! one: on 2026-11-08 workspace clippy failed on `main` for an hour after a
//! merge. So the merge runs the checks that a rebase can break on the
//! branch's worktree as it stands, and merges only when they pass:
//!
//! - `cargo fmt --all -- --check`;
//! - `cargo clippy --workspace --all-targets -- -D warnings`, and the same
//!   for Windows ARM64 when llvm-mingw is found, on the PATH or in the place
//!   that `cargo xtask windows-toolchain` fills;
//! - the check that every test below the CLI and the UI says why it is
//!   there (`test_reasons`);
//! - the check that every command runs from both apps
//!   (`every_command_runs_from_both_apps`), and that every control which a
//!   scenario for Windows names is in the Windows app
//!   (`every_control_that_a_windows_scenario_names_is_in_the_windows_app`);
//! - the check that every command is in the README
//!   (`every_command_is_in_the_readme`);
//! - the tests whose replies are pinned to an exact value (the schema and
//!   version snapshots, and the templates' kern digest), which a changed
//!   description, a new field or a moved drawing breaks;
//! - the check that every hint written in the code has its translations
//!   (`hints_are_translated`);
//! - the whole CLI suite, when the branch changed the code that draws
//!   outlines or a template (see [`DRAWS`]): a drawing that moves breaks
//!   tests that read drawings, and those are too slow for every merge. A
//!   run of it that passed on the same tree counts (`cargo xtask suite` in
//!   the worktree records one), and the merge then runs none (see `suite`);
//! - `cargo deny check`, when the branch changed `Cargo.lock`; when it
//!   fails, `main` is checked too, so a newly published advisory is named as
//!   `main`'s and not the branch's. Otherwise `main`'s advisories are
//!   checked once a day, and a failure there is a warning.
//!
//! The slow tests stay with the worker's own gate. The checks run in the
//! branch's worktree, so they build in its own build folder, and the main
//! checkout's folder stays as it is.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use xshell::{Shell, cmd};

/// The branch that every change is merged into.
const MAIN: &str = "main";

/// The linker of llvm-mingw for Windows ARM64; with it found, the
/// cross-check can run (README, Windows).
const WINDOWS_LINKER: &str = crate::windows_toolchain::LINKER;

/// What draws outlines: the code that expands a skeleton into an outline,
/// and the templates, whose skeletons every fresh font starts from. A
/// change to either moves drawings that tests across the CLI suite read (a
/// digest, a snapshot of a layout, a letter's pen scale), so the whole
/// suite runs before `main` takes it. The templates were not on this list
/// until 2026-11-13: a change to two of them broke six tests, and the merge
/// passed in under three minutes.
const DRAWS: [&str; 8] = [
    "crates/loveletter-font/src/expand",
    "crates/loveletter-font/src/craft.rs",
    "crates/loveletter-font/src/parts.rs",
    "crates/loveletter-font/src/outline_overrides.rs",
    "crates/loveletter-font/src/template",
    // How a stroke's width follows the weight, and how a ligature's letters
    // are placed: both draw outlines, in any test's font.
    "crates/loveletter-font/src/width_rules.rs",
    "crates/loveletter-font/src/compose.rs",
    // The format's number stands in the replies that tests read. A change
    // of it failed eleven tests in nine modules on main (2026-11-25), and
    // no quick check had run one of them.
    "crates/loveletter-format/src/lib.rs",
];

/// Check `branch` in its worktree, fast-forward `main` to it, and with
/// `remove` delete the worktree and the branch.
pub fn merge(sh: &Shell, root: &Path, branch: &str, remove: bool) -> Result<()> {
    if root.join(".git").is_file() {
        bail!(
            "{} is a worktree. Run `cargo xtask merge` in the main checkout, whose `.git` is a folder",
            root.display()
        );
    }
    let on = git(root, &["symbolic-ref", "--short", "HEAD"])
        .context("read which branch the main checkout is on")?;
    if on != MAIN {
        bail!(
            "the main checkout is on `{on}`, not on `{MAIN}`. Switch it to `{MAIN}` (`git switch {MAIN}`), then run this again"
        );
    }
    if git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
    .is_err()
    {
        bail!("there is no branch `{branch}`; `git branch` lists the branches");
    }
    let tip = git(root, &["rev-parse", "--short=12", branch])?;
    let main_tip = git(root, &["rev-parse", "--short=12", MAIN])?;
    if tip == main_tip {
        bail!("`{branch}` is at `{MAIN}` already ({tip}); there is nothing to merge");
    }
    if git(root, &["merge-base", "--is-ancestor", MAIN, branch]).is_err() {
        bail!(
            "`{branch}` is not rebased on `{MAIN}`. In its worktree run `git rebase {MAIN}` and its gate, then run `cargo xtask merge {branch}` again"
        );
    }
    let porcelain = git(root, &["worktree", "list", "--porcelain"])?;
    let Some(worktree) = worktree_of(&porcelain, branch) else {
        bail!(
            "`{branch}` has no worktree, and a merge reads the branch's tree there to see that all of it is committed. Make one: `git worktree add ../loveletter-{branch} {branch}`, then run this again. It needs no build folder: the checks build in the gate checkout"
        );
    };
    if let Some(other) = crate::build_folder::borrowed_from(&worktree) {
        bail!(
            "the worktree {} builds in {}, which is another checkout's build folder, so what was tested there may be the other checkout's build. Delete the link {}/target, build and test the change again, then run this again",
            worktree.display(),
            other.display(),
            worktree.display()
        );
    }
    let changed = git(
        &worktree,
        &["status", "--porcelain", "--untracked-files=no"],
    )?;
    if !changed.is_empty() {
        bail!(
            "the worktree {} has changes that are not committed:\n{changed}\nCommit them, so that the checks see what `{MAIN}` gets, then run this again",
            worktree.display()
        );
    }
    let checked_out = git(&worktree, &["rev-parse", "--short=12", "HEAD"])?;
    if checked_out != tip {
        bail!(
            "the worktree {} is at {checked_out}, not at the tip of `{branch}` ({tip}). Check the branch out there, then run this again",
            worktree.display()
        );
    }

    // One merge at a time uses the gate checkout.
    let _gate_lock = crate::run_lock::take(
        &std::env::temp_dir().join("loveletter-merge-gate.lock"),
        "merge: another merge is checking; waiting for it to finish",
    )?;
    let checked_in = gate_checkout(root, &worktree, &tip);
    eprintln!(
        "merge: checking `{branch}` ({tip}) in {} as it will stand on `{MAIN}`",
        checked_in.display()
    );
    let started = Instant::now();
    {
        let _in_worktree = sh.push_dir(&checked_in);
        step(
            sh,
            branch,
            &worktree,
            &["cargo", "fmt", "--all", "--", "--check"],
        )?;
        step(
            sh,
            branch,
            &worktree,
            &[
                "cargo",
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
        )?;
        if crate::windows_toolchain::found().is_some() {
            // The fetched toolchain comes in front of the PATH, which may
            // hold none of its programs.
            let _env = crate::windows_toolchain::path_with_toolchain()
                .map(|path| sh.push_env("PATH", path));
            // Both Windows machines: the VM runs ARM64, and a PC is most
            // often x86_64, which nothing else builds at a merge. The two
            // share their code but for the Windows App Runtime package that
            // the app asks for.
            for target in WINDOWS_TARGETS {
                step(
                    sh,
                    branch,
                    &worktree,
                    &[
                        "cargo",
                        "clippy",
                        "--target",
                        target,
                        "--workspace",
                        "--all-targets",
                        "--",
                        "-D",
                        "warnings",
                    ],
                )?;
            }
        } else {
            eprintln!(
                "merge: llvm-mingw is not found ({WINDOWS_LINKER}), so the Windows clippy (ARM64 and x86_64) was skipped. `cargo xtask windows-toolchain` fetches it into the cache, where this gate finds it"
            );
        }
        let reasons = crate::test_reasons::check(&checked_in)?;
        if let Some(wrong) = reasons.moving_up_against_ceiling() {
            bail!(
                "{wrong}. Commit that in {}, and run this again",
                worktree.display()
            );
        }
        if !reasons.missing.is_empty() {
            eprintln!("{}", crate::test_reasons::report(&reasons));
            bail!(
                "{} test modules and test files on `{branch}` say nothing about why the CLI and the UI could not own their tests (listed above). Add the reason in {}, commit, and run this again",
                reasons.missing.len(),
                worktree.display()
            );
        }
        eprintln!(
            "merge: every one of the {} test modules and files below the CLI and the UI says why it is there",
            reasons.checked
        );
        step(
            sh,
            branch,
            &worktree,
            &[
                "cargo",
                "test",
                "-q",
                "-p",
                "loveletter-ui-ids",
                "--test",
                "command_controls",
                "every_command_runs_from_both_apps",
            ],
        )?;
        step(
            sh,
            branch,
            &worktree,
            &[
                "cargo",
                "test",
                "-q",
                "-p",
                "loveletter-ui-ids",
                "--test",
                "windows_scenarios",
            ],
        )?;
        step(
            sh,
            branch,
            &worktree,
            &[
                "cargo",
                "test",
                "-q",
                "-p",
                "loveletter-ui-ids",
                "--test",
                "app_actors",
            ],
        )?;
        // Every identifier is set by the apps, or the list of identifiers
        // set on some systems only says why. Two changes that merged one
        // after the other broke it together on 2026-11-23: one wrote the
        // list, the other set an identifier on Windows too. Only the
        // coverage run said so.
        step(
            sh,
            branch,
            &worktree,
            &[
                "cargo",
                "test",
                "-q",
                "-p",
                "loveletter-ui-ids",
                "--test",
                "identifiers",
            ],
        )?;
        step(
            sh,
            branch,
            &worktree,
            &[
                "cargo",
                "test",
                "-q",
                "-p",
                "loveletter-cli",
                "--test",
                "cli",
                "readme::every_command_is_in_the_readme",
            ],
        )?;
        // A reply that a person or an agent reads as an exact value: a new
        // field, a new sentence of help or a drawing that moved breaks one of
        // these, and `main` must not take a change that breaks a test. Every
        // test that holds a snapshot runs, found in the code: on 2026-11-22
        // a new field of `kern list` broke its snapshot, which no step here
        // ran, and only the coverage run said so.
        // `cli.rs` takes no new tests, so that changes made side by side add
        // theirs in different files and do not conflict.
        // The two digests of the templates run in this one step: the kerning
        // tables and the outlines. A new letter in a template moves both, and
        // a run that stops at the first reports both new values. On
        // 2026-11-24 the outlines' digest ran only with the whole suite, so
        // one letter took three runs of the gate.
        let mut pinned = vec![
            "cli::the_measure_and_its_version_move_together".to_owned(),
            "cli::the_drawing_and_its_engine_move_together".to_owned(),
            "test_files::cli_rs_takes_no_new_tests".to_owned(),
        ];
        pinned.extend(snapshot_tests(
            &worktree.join("crates/loveletter-cli/tests/cli"),
        )?);
        let mut command = vec![
            "cargo",
            "test",
            "-q",
            "-p",
            "loveletter-cli",
            "--test",
            "cli",
            "--",
        ];
        command.extend(pinned.iter().map(String::as_str));
        command.push("--exact");
        step(sh, branch, &worktree, &command)?;
        // The unit tests of the caption table and of xtask itself take a
        // second, and no other step of the merge runs them: two of them
        // reached `main` failing, and only the coverage run said so.
        // The caption table is named beside the CLI: cargo then builds the
        // font crate with the features that the steps above built it with.
        // Named alone, the table's tests built that crate again, which took
        // 58 s for a test of 0.02 s.
        for command in [
            &[
                "cargo",
                "test",
                "-q",
                "-p",
                "loveletter-cli",
                "-p",
                "loveletter-ui-text",
                "--lib",
                // Every hint has its translations, or stays under the
                // ceiling: a hint in English reached `main` on 2026-11-12,
                // and only the coverage run said so. The test takes 0.4 s.
                "--test",
                "hints_are_translated",
            ][..],
            &["cargo", "test", "-q", "-p", "xtask", "--bin", "xtask"][..],
        ] {
            step(sh, branch, &worktree, command)?;
        }
        let mut asked = vec!["diff", "--name-only", MAIN, branch, "--"];
        asked.extend(DRAWS);
        let drawn = git(root, &asked)?;
        if !drawn.is_empty() {
            eprintln!(
                "merge: `{branch}` changed the code or the templates that draw outlines, so it \
                 must pass the whole CLI suite (a run takes about a quarter of an hour)"
            );
            // A run that passed on this very tree is this check: the
            // worker's own run in the worktree, or an earlier merge's. The
            // suite runs here only when no such run is recorded, and then
            // in its turn, after any other run of it on this machine.
            crate::suite::for_the_merge(&checked_in).with_context(|| {
                format!(
                    "the whole CLI suite failed on `{branch}` as rebased. Fix it in {}, commit, and run `cargo xtask merge {branch}` again",
                    worktree.display()
                )
            })?;
        }
        if git(root, &["diff", "--quiet", MAIN, branch, "--", "Cargo.lock"]).is_err() {
            eprintln!("merge: `{branch}` changed Cargo.lock, so the dependencies are checked");
            if let Err(e) = step(sh, branch, &worktree, &["cargo", "deny", "check"]) {
                // An advisory published since the last check fails `main`
                // as well, and must not be laid at this branch's door
                // (2026-11-23: chrono, met by the outline stamps).
                if !advisories_pass(root) {
                    bail!(
                        "`cargo deny check` fails on `main` too, so its cause is not `{branch}`: an advisory was published since the last check. Fix it on `main` in a change of its own (upgrade the crate, or add an `ignore` with its reason to deny.toml), merge that, then merge `{branch}` again"
                    );
                }
                return Err(e);
            }
        } else if advisories_due(root) {
            // A branch that leaves Cargo.lock alone runs no check of the
            // dependencies, so a new advisory would wait for the next branch
            // that changes it. Once a day, `main` is checked instead.
            if advisories_pass(root) {
                eprintln!("merge: `main`'s dependencies have no new advisory (checked once a day)");
            } else {
                eprintln!(
                    "merge: warning: `cargo deny check advisories` fails on `main`: an advisory was published since the last check. Fix it on `main` in a change of its own (upgrade the crate, or add an `ignore` with its reason to deny.toml); `{branch}` is not its cause"
                );
            }
        }
    }
    eprintln!(
        "merge: `{branch}` passed the checks in {:.1} min",
        started.elapsed().as_secs_f64() / 60.0
    );

    // The coverage layers whose slices cover `main` as it stands. A merge
    // that changes what a layer covers makes its slices stale, and a report
    // that was complete can then no longer be committed. The merge says so
    // at once; without that, only the next `coverage-check` did (a change
    // to one test file on 2026-11-13 cost the two CLI layers, 45 minutes).
    let layers = || -> Vec<(&str, &str)> {
        ["linux", "macos"]
            .into_iter()
            .flat_map(|platform| ["cli", "crate", "ui"].map(|layer| (platform, layer)))
            .filter(|(platform, layer)| crate::coverage::layer_is_current(root, platform, layer))
            .collect()
    };
    let current_before = layers();

    cmd!(sh, "git merge --ff-only {branch}").run().with_context(|| {
        format!(
            "`{MAIN}` could not be fast-forwarded to `{branch}`. If `{MAIN}` moved since the checks began, rebase the branch and run this again; if the main checkout holds changes to files that the branch changes, commit or set them aside first"
        )
    })?;
    let merged = git(root, &["rev-parse", "--short=12", MAIN])?;
    println!("merge: `{MAIN}` is at {merged}, the tip of `{branch}`");
    let current_after = layers();
    let stale: Vec<String> = current_before
        .iter()
        .filter(|layer| !current_after.contains(layer))
        .map(|(platform, layer)| format!("{layer} on {platform}"))
        .collect();
    if !stale.is_empty() {
        eprintln!(
            "merge: this change is newer than the coverage of these layers: {}. `cargo xtask coverage` runs them again and skips the layers that are current.",
            stale.join(", ")
        );
    }
    hand_over_the_build(&checked_in, root);
    // The hand-over adds this branch's build to the builds that the main
    // checkout holds, and no gate builds there, so nothing pruned that
    // folder: after a dozen merges in a day it held 102 GB, and the disk
    // had 5 GB left (2026-11-14). The prune takes the earlier builds and
    // keeps this one; it took 23 s for 78 GB.
    if cfg!(target_os = "macos")
        && let Err(e) = crate::prune::prune_and_report(&root.join("target"))
    {
        eprintln!("merge: the main checkout's build folder was not pruned: {e:#}");
    }
    // The gate checkout keeps its build from merge to merge, and every
    // branch adds its own copies of the crates that it changed.
    if checked_in != worktree
        && let Err(e) = crate::prune::prune_and_report(&checked_in.join("target"))
    {
        eprintln!("merge: the gate checkout's build folder was not pruned: {e:#}");
    }
    if remove {
        cmd!(sh, "git worktree remove {worktree}").run().with_context(|| {
            format!(
                "the worktree {} was not removed; `{branch}` is merged all the same. `git worktree remove --force {}` removes it with the files that git does not track",
                worktree.display(),
                worktree.display()
            )
        })?;
        cmd!(sh, "git branch -d {branch}").run()?;
        println!(
            "merge: removed the worktree {} and the branch `{branch}`",
            worktree.display()
        );
    }
    Ok(())
}

/// The two Windows machines that the gate cross-checks.
const WINDOWS_TARGETS: [&str; 2] = ["aarch64-pc-windows-gnullvm", "x86_64-pc-windows-gnullvm"];

/// The profile folders of a build folder that a merged worktree hands to
/// the main checkout: this Mac's own, and the Windows cross-checks'.
const HANDED_OVER: [&str; 3] = [
    "debug",
    "aarch64-pc-windows-gnullvm/debug",
    "x86_64-pc-windows-gnullvm/debug",
];

/// Give the main checkout the build that the merged worktree just made.
///
/// A new worktree starts with a copy of the main checkout's build folder,
/// so that it compiles only what its change touches. Nobody builds in the
/// main checkout, though, so that folder stood still while `main` moved:
/// after the update to Rust 1.100 it held nothing that cargo could use,
/// and each new worktree compiled everything (8 minutes, and a merge
/// check of 6). The worktree's build is of the very commit that `main`
/// now stands at, so it is the copy to start the next worktree from.
///
/// The copy is APFS's (`cp -c`): it takes no time and no room until a file
/// changes. On another file system the step is left out. The older copies
/// that it leaves beside the new ones go with the next prune.
fn hand_over_the_build(worktree: &Path, root: &Path) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let own = own_packages(root);
    for profile in HANDED_OVER {
        let from = worktree.join("target").join(profile);
        let into = root.join("target").join(profile);
        if !from.is_dir() || std::fs::create_dir_all(&into).is_err() {
            continue;
        }
        // `from/.` copies what the folder holds into the one that exists.
        let copied = Command::new("cp")
            .args(["-c", "-R"])
            .arg(from.join("."))
            .arg(&into)
            .status();
        match copied {
            Ok(status) if status.success() => {
                let dropped = drop_own_units(&into, &own);
                println!(
                    "merge: the main checkout's {} now holds this branch's build{}",
                    into.display(),
                    if dropped == 0 {
                        String::new()
                    } else {
                        format!(
                            ", without the {dropped} units of the workspace's own packages (their programs hold the worktree's path, and cargo builds them again here)"
                        )
                    }
                );
            }
            _ => eprintln!(
                "merge: the build in {} could not be copied to the main checkout; a new worktree will compile more",
                from.display()
            ),
        }
    }
}

/// Delete, from a profile folder that was just handed over, the units of
/// the workspace's own packages (`own`), and return how many went. The
/// dependencies stay: they are the bulk of the build, and they hold no
/// path of a checkout.
///
/// A test program holds the folder of its crate (`env!("CARGO_MANIFEST_DIR")`,
/// and the snapshot library does the same), and reads its data files and
/// the README from there. Cargo judges a unit by the times of its source
/// files, and in the main checkout those are older than the copied build,
/// so cargo ran the copied program: after the worktree was removed, seven
/// CLI tests in the main checkout failed with "No such file or directory"
/// under `../loveletter-merge-says-stale` (2026-11-13). While the worktree
/// stood, they would have read its files in silence.
///
/// Nothing in a unit's records says that it holds a path (a first fix
/// looked for the worktree's path in `fingerprint/dep-*`, and the CLI test
/// program's record does not name it). A new worktree builds the
/// workspace's own packages again in any case, because its source files
/// are newer than the copy, so these units save nobody a build.
fn drop_own_units(profile: &Path, own: &[String]) -> usize {
    let mut dropped = 0;
    for package in own {
        let Ok(units) = std::fs::read_dir(profile.join("build").join(package)) else {
            continue;
        };
        for unit in units.flatten() {
            if std::fs::remove_dir_all(unit.path()).is_ok() {
                dropped += 1;
            }
        }
    }
    dropped
}

/// The names of the workspace's own packages, as cargo lists them. Empty
/// when cargo cannot say, and then the hand-over drops nothing.
fn own_packages(root: &Path) -> Vec<String> {
    let listed = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(root)
        .output();
    let Ok(listed) = listed else {
        return Vec::new();
    };
    let Ok(metadata) = serde_json::from_slice::<serde_json::Value>(&listed.stdout) else {
        return Vec::new();
    };
    metadata["packages"]
        .as_array()
        .map(|packages| {
            packages
                .iter()
                .filter_map(|p| p["name"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Run one check in the branch's worktree, and say what to do when it fails.
/// Whether `main`'s dependencies pass `cargo deny check advisories`, in the
/// main checkout. The time of the check is kept, for [`advisories_due`].
fn advisories_pass(root: &Path) -> bool {
    let passed = Command::new("cargo")
        .args(["deny", "check", "advisories"])
        .current_dir(root)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let _ = std::fs::write(advisories_stamp(root), "");
    passed
}

/// The file whose time says when `main`'s advisories were last checked.
fn advisories_stamp(root: &Path) -> PathBuf {
    root.join("target").join("merge-advisories-checked")
}

/// Whether `main`'s advisories were last checked a day ago or more.
fn advisories_due(root: &Path) -> bool {
    std::fs::metadata(advisories_stamp(root))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| std::time::SystemTime::now().duration_since(at).ok())
        .is_none_or(|age| age >= std::time::Duration::from_secs(24 * 60 * 60))
}

fn step(sh: &Shell, branch: &str, worktree: &Path, command: &[&str]) -> Result<()> {
    let started = Instant::now();
    let shown = command.join(" ");
    let (program, args) = command.split_first().context("a check names its program")?;
    sh.cmd(program).args(args).run().with_context(|| {
        format!(
            "`{shown}` failed on `{branch}` as rebased. Fix it in {}, commit, and run `cargo xtask merge {branch}` again",
            worktree.display()
        )
    })?;
    eprintln!(
        "merge: `{shown}` passed in {:.0} s",
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

/// Where the checks run: a fixed checkout beside the main one
/// (`../loveletter-gate`), moved to the tip of the branch. Its build folder
/// stays from merge to merge, and its paths stay the same, so a check
/// compiles only what changed since the branch checked before it. A branch's
/// own worktree took a copy of the main checkout's build, which holds no
/// unit of the workspace's own crates (see [`drop_own_units`]), so a branch
/// that was never built there compiled every crate of the workspace in its
/// gate: six minutes against three (item 371, 2026-11-16). When the
/// checkout cannot be prepared, the checks run in the worktree as before.
fn gate_checkout(root: &Path, worktree: &Path, tip: &str) -> PathBuf {
    let Some(gate) = root.parent().map(|parent| parent.join("loveletter-gate")) else {
        return worktree.to_path_buf();
    };
    let ready = (|| -> Result<()> {
        if gate.join(".git").exists() {
            crate::build_folder::keep_out_of_spotlight(&gate)?;
            git(&gate, &["checkout", "--detach", "--force", tip])?;
            // A check leaves nothing behind but its build, which git ignores.
            git(&gate, &["clean", "-f", "-d"])?;
        } else {
            let path = gate
                .to_str()
                .context("the gate checkout's path is not text")?;
            git(root, &["worktree", "add", "--detach", path, tip])?;
            // Its build folder starts as a copy of the main checkout's.
            crate::build_folder::copy_into(root, &gate)?;
        }
        Ok(())
    })();
    match ready {
        Ok(()) => {
            drop_builds_no_check_makes(&gate);
            gate
        }
        Err(e) => {
            eprintln!(
                "merge: the gate checkout {} could not be prepared ({e:#}); the checks run in the branch's worktree",
                gate.display()
            );
            worktree.to_path_buf()
        }
    }
}

/// The checks of a merge run plain, so the gate checkout never builds
/// instrumented. Its build folder starts as a copy of the main checkout's,
/// which does hold an instrumented build, and nothing ever wrote or pruned
/// that copy: on 2026-11-23 it held 12 GB, a week old, while the disk stood
/// under the floor at which a gate refuses to start.
fn drop_builds_no_check_makes(gate: &Path) {
    let instrumented = gate.join("target").join("instrumented");
    if !instrumented.is_dir() {
        return;
    }
    match std::fs::remove_dir_all(&instrumented) {
        Ok(()) => eprintln!(
            "merge: removed the instrumented build from the gate checkout's build folder; no check of a merge makes one"
        ),
        Err(e) => eprintln!(
            "merge: the instrumented build in {} was not removed: {e}",
            instrumented.display()
        ),
    }
}

/// The path of the worktree that has `branch` checked out, from what
/// `git worktree list --porcelain` prints.
fn worktree_of(porcelain: &str, branch: &str) -> Option<PathBuf> {
    let wanted = format!("branch refs/heads/{branch}");
    porcelain.split("\n\n").find_map(|entry| {
        let mut lines = entry.lines();
        let path = lines.next()?.strip_prefix("worktree ")?;
        lines
            .any(|line| line == wanted)
            .then(|| PathBuf::from(path))
    })
}

/// Run git in `dir` and return what it printed, trimmed; a failure carries
/// git's own words.
pub(crate) fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .context("run git")?;
    if !out.status.success() {
        bail!(
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// The tests in the CLI's test files that hold a snapshot (`snapshot!`),
/// by the names that `cargo test --exact` takes: the file's module, then the
/// test.
fn snapshot_tests(folder: &Path) -> Result<Vec<String>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).with_context(|| format!("read {}", folder.display()))? {
        let path = entry?.path();
        let Some(module) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|_| path.extension().is_some_and(|e| e == "rs"))
        else {
            continue;
        };
        if module == "main" {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        found.extend(
            tests_holding_a_snapshot(&text)
                .into_iter()
                .map(|test| format!("{module}::{test}")),
        );
    }
    found.sort();
    Ok(found)
}

/// The names of the `#[test]` functions in `text` whose bodies hold a
/// snapshot. A body runs to the next `#[test]`.
fn tests_holding_a_snapshot(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let starts: Vec<usize> = text.match_indices("#[test]").map(|(at, _)| at).collect();
    for (i, start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(text.len());
        let body = &text[*start..end];
        let Some(after) = body.find("fn ").map(|at| &body[at + 3..]) else {
            continue;
        };
        let name: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() && body.contains("snapshot!") {
            names.push(name);
        }
    }
    names
}

// Why not the CLI or the UI: no command or window runs xtask. The merge itself needs a
// repository with branches and worktrees and runs the gates, so the parsing of git's listing
// is checked on its own.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_that_holds_a_snapshot_is_found_and_one_that_does_not_is_not() {
        let text = "#[test]\nfn pins() {\n    insta::assert_json_snapshot!(\"x\", 1);\n}\n\n\
                    #[test]\n#[ignore]\nfn reads() {\n    assert_eq!(1, 1);\n}\n";
        assert_eq!(tests_holding_a_snapshot(text), ["pins"]);
    }

    #[test]
    fn the_gate_checkout_keeps_no_instrumented_build() {
        let gate = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let target = gate.path().join("target");
        let instrumented = target.join("instrumented/debug/deps");
        let plain = target.join("debug/deps");
        for dir in [&instrumented, &plain] {
            std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{e}"));
            std::fs::write(dir.join("liba.rlib"), "a").unwrap_or_else(|e| panic!("{e}"));
        }
        drop_builds_no_check_makes(gate.path());
        assert!(!target.join("instrumented").exists());
        assert!(plain.join("liba.rlib").exists(), "the plain build stays");
        // A second run finds nothing to remove.
        drop_builds_no_check_makes(gate.path());
        assert!(plain.join("liba.rlib").exists());
    }

    #[test]
    fn the_workspaces_own_units_are_not_handed_over() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = dir.path().join("main/target/debug");
        let unit = |package: &str, hash: &str| {
            let folder = profile.join("build").join(package).join(hash);
            std::fs::create_dir_all(folder.join("fingerprint")).unwrap_or_else(|e| panic!("{e}"));
            std::fs::create_dir_all(folder.join("out")).unwrap_or_else(|e| panic!("{e}"));
            folder
        };
        let (cli, tests) = (
            unit("loveletter-cli", "aaaa"),
            unit("loveletter-cli", "bbbb"),
        );
        let dependency = unit("kurbo", "cccc");
        let own = ["loveletter-cli".to_owned(), "xtask".to_owned()];
        assert_eq!(drop_own_units(&profile, &own), 2);
        assert!(!cli.exists() && !tests.exists());
        assert!(dependency.exists());
        assert_eq!(drop_own_units(&profile, &own), 0);
    }

    #[test]
    fn cargo_names_the_workspaces_own_packages() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let own = own_packages(&root);
        assert!(own.iter().any(|p| p == "xtask"), "{own:?}");
        assert!(own.iter().any(|p| p == "loveletter-cli"), "{own:?}");
        assert!(!own.iter().any(|p| p == "kurbo"), "{own:?}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_merged_worktree_hands_its_build_to_the_main_checkout() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (worktree, root) = (dir.path().join("worktree"), dir.path().join("main"));
        let write = |path: &Path, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap_or(path))
                .unwrap_or_else(|e| panic!("{e}"));
            std::fs::write(path, text).unwrap_or_else(|e| panic!("{e}"));
        };
        // The main checkout holds an older unit; the worktree a newer one
        // and the program built from it.
        write(
            &root.join("target/debug/build/serde/1111/out/libserde.rlib"),
            "old",
        );
        write(
            &worktree.join("target/debug/build/serde/2222/out/libserde.rlib"),
            "new",
        );
        write(&worktree.join("target/debug/loveletter"), "program");
        hand_over_the_build(&worktree, &root);
        let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap_or_default();
        assert_eq!(
            read("target/debug/build/serde/2222/out/libserde.rlib"),
            "new"
        );
        assert_eq!(read("target/debug/loveletter"), "program");
        // What the main checkout held stays for the prune to judge.
        assert_eq!(
            read("target/debug/build/serde/1111/out/libserde.rlib"),
            "old"
        );
        // A worktree with no build hands nothing over and fails nothing.
        hand_over_the_build(&dir.path().join("no-such-worktree"), &root);
    }

    #[test]
    fn the_worktree_of_a_branch_is_found_in_the_porcelain_listing() {
        let listing = "worktree /Users/me/loveletter\nHEAD 1a6ad976f6296f54c7c029bc6565d297a990ebde\nbranch refs/heads/main\n\n\
                       worktree /Users/me/loveletter-one-pen\nHEAD f08c384b585ee01d210408c1380d408590023641\nbranch refs/heads/one-pen\n\n\
                       worktree /Users/me/loveletter-detached\nHEAD 7f432c90f64c7cde9cafdd8f16bb76b20cacd5f5\ndetached\n";
        assert_eq!(
            worktree_of(listing, "one-pen"),
            Some(PathBuf::from("/Users/me/loveletter-one-pen"))
        );
        assert_eq!(
            worktree_of(listing, "main"),
            Some(PathBuf::from("/Users/me/loveletter"))
        );
        // A branch whose name starts another branch's name is not that branch.
        assert_eq!(worktree_of(listing, "one"), None);
        assert_eq!(worktree_of(listing, "web-fonts"), None);
        assert_eq!(worktree_of("", "main"), None);
    }
}
