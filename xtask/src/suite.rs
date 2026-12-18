//! `cargo xtask suite`: the whole CLI suite, one run at a time on this
//! machine, with a record that it passed on a tree.
//!
//! A change to the code that draws outlines must pass the whole CLI suite,
//! which takes over ten minutes. The worker ran it in the worktree, and the
//! merge ran it again in the gate checkout, on the same tree. Each run
//! starts as many test threads as the machine has cores, so two runs side
//! by side ask for twice the cores: on 2026-11-27 two changes that ended
//! together put the Mac at a load of 103 to 125 (item 522).
//!
//! Two things end that:
//!
//! - **The record.** A run of the whole suite that passed writes a record:
//!   the hash of the tree that it tested, and what outside the tree decides
//!   the result (see [`Surroundings`]). The merge reads the record of the
//!   tree that it is about to test, and runs the suite only when there is
//!   none that counts. Only a run writes a record, and only for a tree
//!   whose every file is committed.
//! - **The turn.** Every run of the whole suite on a machine takes one lock
//!   first (`run_lock`), so a second run waits and then has every core.
//!
//! The records lie in the repository's git folder, which every worktree
//! shares (`git rev-parse --git-common-dir`), under
//! `loveletter/suite-passed/`. Nothing there is in the tree, and git sends
//! nothing from there to another repository.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::merge::git;

/// The form of a record. A build that writes another form does not take
/// this build's records, and the suite runs.
const FORM: u32 = 1;

/// How long a record counts. The tests also read what no hash names: the
/// fonts that the system has, its text reader's remembered readings, the
/// caches in the person's cache folder, the date. A change is merged
/// within hours of its suite, so a day loses nothing, and a tree that was
/// tested a week ago is tested again.
const COUNTS_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// How often a run that waits for its turn says so.
const SAYS_EVERY: Duration = Duration::from_secs(60);

/// The command that runs the suite, as a person types it.
const PLAIN: &str = "cargo test -p loveletter-cli --test cli";

/// What outside the tree decides how the suite comes out. A record counts
/// only for a run in the same surroundings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Surroundings {
    /// What `rustc -vV` prints in the checkout: the compiler's version,
    /// its commit, the machine that it builds for, its LLVM.
    pub toolchain: String,
    /// The system and its version (`uname -srm`).
    pub system: String,
    /// The machine's own identifier, so that a record which came with a
    /// copied folder counts on no other machine.
    pub machine: String,
    /// The switches in the environment that change a build or a test, each
    /// as `NAME=value`, sorted.
    pub switches: Vec<String>,
}

/// Whether the variable `name` changes what cargo builds or what a test
/// does: loveletter's own switches, and the ones that give the compiler
/// other flags, another profile or another build folder.
fn is_a_switch(name: &str) -> bool {
    name.starts_with("LOVELETTER_")
        || name.starts_with("CARGO_PROFILE_")
        || name.starts_with("CARGO_BUILD_")
        || [
            "RUSTFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
            "RUSTC_WRAPPER",
            "RUSTC_BOOTSTRAP",
            "CARGO_TARGET_DIR",
            "CARGO_INCREMENTAL",
        ]
        .contains(&name)
}

/// The switches among `vars`, as [`Surroundings::switches`] keeps them.
fn switches(vars: impl Iterator<Item = (String, String)>) -> Vec<String> {
    let mut found: Vec<String> = vars
        .filter(|(name, _)| is_a_switch(name))
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    found.sort();
    found
}

/// What `program` prints with `args`, run in `dir`; empty when it cannot
/// run.
fn said(dir: &Path, program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .current_dir(dir)
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}

impl Surroundings {
    /// The surroundings of a run in `checkout` now. The compiler is asked
    /// there, since the checkout's `rust-toolchain.toml` chooses it.
    pub fn now(checkout: &Path) -> Self {
        let machine = [
            said(checkout, "sysctl", &["-n", "kern.uuid"]),
            std::fs::read_to_string("/etc/machine-id")
                .map(|id| id.trim().to_owned())
                .unwrap_or_default(),
            said(checkout, "hostname", &[]),
        ]
        .into_iter()
        .find(|id| !id.is_empty())
        .unwrap_or_default();
        let system = match said(checkout, "uname", &["-srm"]) {
            system if system.is_empty() => {
                format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
            }
            system => system,
        };
        Surroundings {
            toolchain: said(checkout, "rustc", &["-vV"]),
            system,
            machine,
            switches: switches(std::env::vars_os().filter_map(|(name, value)| {
                Some((
                    name.into_string().ok()?,
                    value.to_string_lossy().into_owned(),
                ))
            })),
        }
    }

    /// The compiler in a few words (`rustc 1.100.0 (… 2026-11-10)`).
    fn compiler(&self) -> &str {
        self.toolchain.lines().next().unwrap_or("no compiler")
    }
}

/// The record of one run of the whole suite that passed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// The form of this record ([`FORM`]).
    pub form: u32,
    /// The hash of the tree that the run tested (`HEAD^{tree}`): it names
    /// every committed file and nothing else, so a rebase that changes no
    /// file keeps it, and any change to a file moves it.
    pub tree: String,
    /// The commit that was checked out, for the person who reads the record.
    pub commit: String,
    /// The checkout that the run was in.
    pub checkout: String,
    pub surroundings: Surroundings,
    /// False when the screen was locked at the run's start or at its end:
    /// the tests that read text with the system's reader then pass without
    /// reading.
    pub read_text: bool,
    /// When the run ended: seconds since 1970, and the local date and time.
    pub finished_at: u64,
    pub finished: String,
    pub wall_seconds: f64,
    /// The processor time of the run and of every process that it waited
    /// for; unknown on a system without a shell that reports it.
    pub cpu_seconds: Option<f64>,
    /// The harness's own last line (`test result: ok. 962 passed; …`).
    pub result: String,
}

/// What a run of the suite saw of its checkout, from which [`not_recorded`]
/// decides whether the run proves anything about a tree.
#[derive(Debug, Clone, Default)]
struct Seen {
    /// The test names that the run was given; a run with any is not whole.
    filters: Vec<String>,
    passed: bool,
    /// The tree's hash and `git status --porcelain` (untracked files too),
    /// when the run started and when it ended.
    tree_before: String,
    tree_after: String,
    changes_before: String,
    changes_after: String,
    /// The folder that the checkout builds in when that is not its own.
    builds_elsewhere: Option<String>,
}

/// Why a run leaves no record, or `None` when it leaves one. A record says
/// "the whole suite passed on this tree", so each case here is a run that
/// cannot say that.
fn not_recorded(seen: &Seen) -> Option<String> {
    let files = |changes: &str| {
        let names: Vec<&str> = changes.lines().map(str::trim).take(3).collect();
        let more = changes.lines().count().saturating_sub(names.len());
        let more = if more == 0 {
            String::new()
        } else {
            format!(" and {more} more")
        };
        format!("{}{more}", names.join(", "))
    };
    if !seen.filters.is_empty() {
        return Some(format!(
            "it ran only the tests named ({}), not the whole suite",
            seen.filters.join(" ")
        ));
    }
    if !seen.passed {
        return Some("the suite failed".to_owned());
    }
    if seen.tree_before.is_empty() {
        return Some("git could not name the tree here".to_owned());
    }
    if !seen.changes_before.is_empty() {
        return Some(format!(
            "the checkout held files that are not committed when the run started ({}), so the run tested no tree that a commit names. Commit them and run this again",
            files(&seen.changes_before)
        ));
    }
    if !seen.changes_after.is_empty() {
        return Some(format!(
            "files changed while the suite ran ({}), so the run tested no one tree. Commit them and run this again",
            files(&seen.changes_after)
        ));
    }
    if seen.tree_before != seen.tree_after {
        return Some(
            "a commit moved the tree while the suite ran, so the run tested no one tree. Run this again"
                .to_owned(),
        );
    }
    if let Some(folder) = &seen.builds_elsewhere {
        return Some(format!(
            "the checkout builds in {folder}, which other checkouts build in too, so the tests may have run another checkout's build"
        ));
    }
    None
}

/// The folder that holds the records of the repository that `checkout`
/// belongs to.
fn records_dir(checkout: &Path) -> Result<PathBuf> {
    let common = git(
        checkout,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .context("find the repository's git folder")?;
    Ok(Path::new(&common).join("loveletter").join("suite-passed"))
}

fn record_path(dir: &Path, tree: &str) -> PathBuf {
    dir.join(format!("{tree}.json"))
}

/// The record that `dir` holds for `tree`: `Ok(None)` when there is none,
/// and an error in words when the file is there and cannot be read.
fn read_record(dir: &Path, tree: &str) -> Result<Option<Record>, String> {
    let path = record_path(dir, tree);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Every record in `dir` that can be read.
fn records(dir: &Path) -> Vec<Record> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .filter_map(|text| serde_json::from_str(&text).ok())
        .collect()
}

/// Keep `record` in `dir`, and delete the records there that no longer
/// count. The file is written whole under another name and then renamed,
/// so a merge never reads half a record.
fn write_record(dir: &Path, record: &Record) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    for old in records(dir) {
        if record.finished_at.saturating_sub(old.finished_at) > COUNTS_FOR.as_secs() {
            let _ = std::fs::remove_file(record_path(dir, &old.tree));
        }
    }
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut file, record)?;
    file.persist(record_path(dir, &record.tree))
        .with_context(|| format!("keep the record in {}", dir.display()))?;
    Ok(())
}

/// What the merge found when it looked for a run that passed on its tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// A record counts: the suite is not run again.
    Taken(Record),
    /// No record names this tree. `newest` is the newest record of another
    /// tree, which is most often this branch before a rebase or a commit.
    NoRecord { newest: Option<Record> },
    /// The file is there and cannot be read.
    Unreadable(String),
    /// A record names this tree, and does not count, for the reason given.
    Refused { record: Record, why: String },
}

/// Judge the record that was `found` for `tree`, in the surroundings `now`
/// at the time `at` (seconds since 1970). `reads_text` says whether a run
/// now would read text (the screen is not locked).
fn judge(
    found: Result<Option<Record>, String>,
    newest: Option<Record>,
    tree: &str,
    now: &Surroundings,
    reads_text: bool,
    at: u64,
) -> Verdict {
    let record = match found {
        Ok(Some(record)) => record,
        Ok(None) => return Verdict::NoRecord { newest },
        Err(e) => return Verdict::Unreadable(e),
    };
    let then = &record.surroundings;
    let why = if record.form != FORM {
        Some(format!(
            "a build that writes records in another form wrote it (form {}, and this build reads form {FORM})",
            record.form
        ))
    } else if record.tree != tree {
        Some(format!(
            "its file is named after this tree, and the record inside names the tree {}",
            short(&record.tree)
        ))
    } else if !record.result.starts_with("test result: ok.") {
        Some(format!(
            "its result line does not say that the tests passed (`{}`)",
            record.result
        ))
    } else if then.machine != now.machine {
        Some("the run was on another machine".to_owned())
    } else if then.toolchain != now.toolchain {
        Some(format!(
            "the run used another toolchain ({} then, {} now)",
            then.compiler(),
            now.compiler()
        ))
    } else if then.system != now.system {
        Some(format!(
            "the system has changed since ({} then, {} now)",
            then.system, now.system
        ))
    } else if then.switches != now.switches {
        let show = |switches: &[String]| {
            if switches.is_empty() {
                "none".to_owned()
            } else {
                switches.join(" ")
            }
        };
        Some(format!(
            "the run had other switches in its environment ({} then, {} now)",
            show(&then.switches),
            show(&now.switches)
        ))
    } else if record.finished_at > at {
        Some("its time lies in the future, so the clock has moved since".to_owned())
    } else if at - record.finished_at > COUNTS_FOR.as_secs() {
        Some(format!(
            "that was {} hours ago, and a record counts for {}: what the tests read outside the tree (the system's fonts, its text reader, the date) may have changed",
            (at - record.finished_at) / 3600,
            COUNTS_FOR.as_secs() / 3600
        ))
    } else if !record.read_text && reads_text {
        Some(
            "the screen was locked then, so the tests that read text passed without reading, and it is unlocked now"
                .to_owned(),
        )
    } else {
        None
    };
    match why {
        Some(why) => Verdict::Refused { record, why },
        None => Verdict::Taken(record),
    }
}

/// The first twelve characters of a hash.
fn short(hash: &str) -> &str {
    hash.get(..12).unwrap_or(hash)
}

/// `path` as a person names it from the checkout `from`: `../loveletter-x`
/// for a checkout beside it, and the whole path otherwise.
fn beside(from: &Path, path: &str) -> String {
    let path = Path::new(path);
    match (from.parent(), path.parent(), path.file_name()) {
        (Some(ours), Some(theirs), Some(name)) if ours == theirs => {
            format!("../{}", name.to_string_lossy())
        }
        _ => path.display().to_string(),
    }
}

impl Verdict {
    /// The one line that says whether the suite runs, and why. `from` is
    /// the checkout that the line is read in.
    pub fn line(&self, from: &Path) -> String {
        let run_of = |record: &Record| {
            format!(
                "the whole CLI suite passed on this tree at {} in {:.0} s, in {}",
                record.finished,
                record.wall_seconds,
                beside(from, &record.checkout)
            )
        };
        match self {
            Verdict::Taken(record) => {
                let unread = if record.read_text {
                    ""
                } else {
                    " (the screen was locked then and is locked now, so the tests that read text did not read)"
                };
                format!("{}: not run again{unread}", run_of(record))
            }
            Verdict::NoRecord { newest: None } => {
                "no run of the whole CLI suite is recorded for this tree (`cargo xtask suite` in the worktree records one), so it runs now".to_owned()
            }
            Verdict::NoRecord {
                newest: Some(other),
            } => format!(
                "no run of the whole CLI suite is recorded for this tree; the newest record is of the tree {} ({}, in {}), and a rebase onto a `main` that moved or a later commit makes another tree. So it runs now",
                short(&other.tree),
                other.finished,
                beside(from, &other.checkout)
            ),
            Verdict::Unreadable(e) => format!(
                "the record of the whole CLI suite for this tree cannot be read ({e}), so it runs now"
            ),
            Verdict::Refused { record, why } => {
                format!("{}, but {why}. So it runs again", run_of(record))
            }
        }
    }

    pub fn taken(&self) -> bool {
        matches!(self, Verdict::Taken(_))
    }
}

/// Whether a run on this machine now reads text: on a Mac with a locked
/// screen, the system's reader refuses, and the tests that read pass
/// without reading.
fn reads_text() -> bool {
    !(cfg!(target_os = "macos") && crate::screen_is_locked())
}

/// The lock that every run of the whole suite on this machine takes.
pub fn lock_path() -> PathBuf {
    std::env::temp_dir().join("loveletter-whole-suite.lock")
}

/// Whether a run of the whole suite holds its turn on this machine now.
pub fn runs_now() -> bool {
    crate::run_lock::held(&lock_path())
}

/// Wait for this run's turn at the whole suite, and hold it until the file
/// that comes back is dropped. `who` names the run in its lines (`suite`,
/// `merge`, `coverage`).
pub fn take_turn(who: &str) -> Result<std::fs::File> {
    crate::run_lock::take_in_turn(
        &lock_path(),
        &format!(
            "{who}: another run of the whole CLI suite is going on this machine, and two at once take twice its cores; waiting for it to end"
        ),
        SAYS_EVERY,
        |line| eprintln!("{line}"),
    )
}

/// The verdict on the tree that `checkout` has checked out, as a merge of
/// it would judge now.
pub fn verdict(checkout: &Path) -> Result<Verdict> {
    let tree = git(checkout, &["rev-parse", "HEAD^{tree}"])?;
    let dir = records_dir(checkout)?;
    let newest = records(&dir)
        .into_iter()
        .filter(|record| record.tree != tree)
        .max_by_key(|record| record.finished_at);
    Ok(judge(
        read_record(&dir, &tree),
        newest,
        &tree,
        &Surroundings::now(checkout),
        reads_text(),
        crate::coverage_slices::unix_now(),
    ))
}

/// `cargo xtask suite --recorded`: say what a merge would say of this
/// checkout's tree, and run nothing.
pub fn say_what_is_recorded(checkout: &Path) -> Result<()> {
    let changes = git(checkout, &["status", "--porcelain"])?;
    if !changes.is_empty() {
        println!(
            "suite: this checkout holds files that are not committed, and a record names a committed tree. This is what is recorded for the tree of its last commit:"
        );
    }
    println!("suite: {}", verdict(checkout)?.line(checkout));
    Ok(())
}

/// What the merge does about the whole suite for the tree in `checkout`
/// (the gate checkout, at the branch's tip): take the record of a run that
/// passed on this tree, or run the suite there. Either way it says which,
/// in one line.
pub fn for_the_merge(checkout: &Path) -> Result<()> {
    let verdict = verdict(checkout)?;
    eprintln!("merge: {}", verdict.line(checkout));
    if verdict.taken() {
        return Ok(());
    }
    run(checkout, "merge", &[])
}

/// Run the suite in `checkout`, in its turn, and keep the record when the
/// run can say that the whole suite passed on a tree. With `filters`, run
/// only the tests that they name, in the same turn, and keep no record.
/// `who` names the run in its lines.
pub fn run(checkout: &Path, who: &str, filters: &[String]) -> Result<()> {
    let state = || {
        (
            git(checkout, &["rev-parse", "HEAD^{tree}"]).unwrap_or_default(),
            git(checkout, &["status", "--porcelain"]).unwrap_or_default(),
        )
    };
    let (tree_before, changes_before) = state();
    let mut seen = Seen {
        filters: filters.to_vec(),
        tree_before,
        changes_before,
        builds_elsewhere: crate::build_folder::borrowed_from(checkout)
            .map(|folder| folder.display().to_string())
            .or_else(|| {
                std::env::var("CARGO_TARGET_DIR")
                    .ok()
                    .filter(|d| !d.is_empty())
            }),
        ..Seen::default()
    };
    // A run that can leave no record says so before its quarter of an hour,
    // not after it.
    let mut expected = seen.clone();
    expected.passed = true;
    expected.tree_after = expected.tree_before.clone();
    if let Some(why) = not_recorded(&expected) {
        eprintln!("{who}: this run will leave no record: {why}");
    }
    let surroundings = Surroundings::now(checkout);
    let read_text_before = reads_text();

    // The build comes before the turn: a run that waits builds meanwhile,
    // and the lock is held only while the tests run.
    let built = Command::new("cargo")
        .args([
            "test",
            "-q",
            "-p",
            "loveletter-cli",
            "--test",
            "cli",
            "--no-run",
        ])
        .current_dir(checkout)
        .status()
        .context("cargo did not start")?;
    if !built.success() {
        bail!("the CLI's tests do not build in {}", checkout.display());
    }
    let turn = take_turn(who)?;
    let mut cargo = Command::new("cargo");
    cargo
        .args(["test", "-q", "-p", "loveletter-cli", "--test", "cli"])
        .current_dir(checkout);
    // The tests start the CLI, which reads who makes a change and which font
    // to open from these two variables. A shell that worked on a font before
    // the run still holds them: with `LOVELETTER_ACTOR=claude`, 17 tests that
    // expect the changes of a person failed, and nothing in the tree was at
    // fault.
    for inherited in ["LOVELETTER_ACTOR", "LOVELETTER_FONT"] {
        cargo.env_remove(inherited);
    }
    if !filters.is_empty() {
        cargo.arg("--").args(filters);
    }
    let started = Instant::now();
    let (passed, result, cpu_seconds) = run_and_read(cargo)?;
    let wall_seconds = started.elapsed().as_secs_f64();
    drop(turn);

    seen.passed = passed;
    (seen.tree_after, seen.changes_after) = state();
    let took = took(wall_seconds, cpu_seconds);
    let dir = records_dir(checkout);
    let Some(why) = not_recorded(&seen) else {
        let record = Record {
            form: FORM,
            tree: seen.tree_before.clone(),
            commit: git(checkout, &["rev-parse", "--short=12", "HEAD"]).unwrap_or_default(),
            checkout: checkout.display().to_string(),
            surroundings,
            read_text: read_text_before && reads_text(),
            finished_at: crate::coverage_slices::unix_now(),
            finished: said(checkout, "date", &["+%Y-%m-%d %H:%M"]),
            wall_seconds,
            cpu_seconds,
            result,
        };
        match dir.and_then(|dir| write_record(&dir, &record)) {
            Ok(()) => eprintln!(
                "{who}: the whole CLI suite passed on the tree {} in {took}. The run is recorded, and a merge of this tree does not run the suite again",
                short(&record.tree)
            ),
            Err(e) => eprintln!(
                "{who}: the whole CLI suite passed in {took}, but its record was not kept ({e:#}), so a merge runs the suite again"
            ),
        }
        return Ok(());
    };
    if !passed {
        // A tree that fails now has no run that says it passes, whatever
        // an earlier run said: a test that fails once in a few runs must
        // not reach `main` on the strength of the run that it passed.
        if filters.is_empty()
            && seen.changes_before.is_empty()
            && let Ok(dir) = &dir
            && std::fs::remove_file(record_path(dir, &seen.tree_before)).is_ok()
        {
            eprintln!(
                "{who}: an earlier run had passed on this tree; its record is deleted, since this run failed"
            );
        }
        let asked = if filters.is_empty() {
            String::new()
        } else {
            format!(" -- {}", filters.join(" "))
        };
        bail!(
            "`{PLAIN}{asked}` failed in {} after {took}",
            checkout.display()
        );
    }
    eprintln!("{who}: the tests passed in {took}. No record: {why}");
    Ok(())
}

/// How long a run took, in words: the time that the person waited, and
/// with the processor time also how many cores that kept busy.
fn took(wall_seconds: f64, cpu_seconds: Option<f64>) -> String {
    match cpu_seconds {
        Some(cpu) if wall_seconds > 0.0 => format!(
            "{wall_seconds:.0} s ({cpu:.0} s of processor, {:.1} cores busy)",
            cpu / wall_seconds
        ),
        _ => format!("{wall_seconds:.0} s"),
    }
}

/// Run the test command, pass its lines through as they come, and return
/// whether it passed, the harness's last result line and the processor
/// time.
fn run_and_read(cargo: Command) -> Result<(bool, String, Option<f64>)> {
    let mut child = crate::timings::under_the_shell(&cargo)
        .stdout(Stdio::piped())
        .spawn()
        .context("cargo did not start")?;
    let mut result = String::new();
    let mut after_mark = Vec::new();
    let mut marked = false;
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines() {
            let line = line?;
            if line == crate::timings::CPU_MARK {
                marked = true;
            } else if marked {
                after_mark.push(line);
            } else {
                println!("{line}");
                if line.starts_with("test result:") {
                    result = line;
                }
            }
        }
    }
    let status = child.wait()?;
    // `times` prints the shell's own time, then its children's.
    let cpu = after_mark
        .get(1)
        .and_then(|line| crate::timings::parse_times(line));
    Ok((status.success(), result, cpu))
}

// Why not the CLI or the UI: no command or window runs xtask. A run of the
// whole suite takes a quarter of an hour, and a record that must not count
// (another toolchain, another machine, a day old) cannot be made by running
// it, so the decisions are checked on records written by hand.
#[cfg(test)]
mod tests {
    use super::*;

    fn surroundings() -> Surroundings {
        Surroundings {
            toolchain: "rustc 1.100.0 (abc 2026-11-10)\nhost: aarch64-apple-darwin".to_owned(),
            system: "Darwin 27.2.0 arm64".to_owned(),
            machine: "0000-1111".to_owned(),
            switches: Vec::new(),
        }
    }

    const TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
    const NOW: u64 = 1_795_000_000;

    fn record() -> Record {
        Record {
            form: FORM,
            tree: TREE.to_owned(),
            commit: "0123456789ab".to_owned(),
            checkout: "/work/loveletter-one-pen".to_owned(),
            surroundings: surroundings(),
            read_text: true,
            finished_at: NOW - 600,
            finished: "2026-11-27 05:12".to_owned(),
            wall_seconds: 643.2,
            cpu_seconds: Some(4100.0),
            result: "test result: ok. 962 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 642.57s".to_owned(),
        }
    }

    fn judged(record: Record, now: &Surroundings) -> Verdict {
        judge(Ok(Some(record)), None, TREE, now, true, NOW)
    }

    fn refusal(verdict: &Verdict) -> &str {
        match verdict {
            Verdict::Refused { why, .. } => why,
            other => panic!("the record was not refused: {other:?}"),
        }
    }

    #[test]
    fn a_run_that_passed_on_this_tree_in_these_surroundings_is_taken() {
        let verdict = judged(record(), &surroundings());
        assert!(verdict.taken());
        assert_eq!(
            verdict.line(Path::new("/work/loveletter-gate")),
            "the whole CLI suite passed on this tree at 2026-11-27 05:12 in 643 s, in ../loveletter-one-pen: not run again"
        );
    }

    #[test]
    fn no_record_for_the_tree_runs_the_suite_and_names_the_newest_other_tree() {
        let gate = Path::new("/work/loveletter-gate");
        let none = judge(Ok(None), None, TREE, &surroundings(), true, NOW);
        assert!(!none.taken());
        assert_eq!(
            none.line(gate),
            "no run of the whole CLI suite is recorded for this tree (`cargo xtask suite` in the worktree records one), so it runs now"
        );
        let mut other = record();
        other.tree = "aaaaaaaaaaaabbbbbbbbbbbbccccccccccccdddd".to_owned();
        let moved = judge(Ok(None), Some(other), TREE, &surroundings(), true, NOW);
        assert!(!moved.taken());
        let line = moved.line(gate);
        assert!(
            line.contains("the newest record is of the tree aaaaaaaaaaaa"),
            "{line}"
        );
        assert!(line.contains("../loveletter-one-pen"), "{line}");
        assert!(line.ends_with("So it runs now"), "{line}");
    }

    #[test]
    fn another_toolchain_system_machine_or_switch_refuses_the_record() {
        let now = surroundings();
        let mut then = record();
        then.surroundings.toolchain = "rustc 1.99.0 (def 2026-10-01)".to_owned();
        let verdict = judged(then, &now);
        assert_eq!(
            refusal(&verdict),
            "the run used another toolchain (rustc 1.99.0 (def 2026-10-01) then, rustc 1.100.0 (abc 2026-11-10) now)"
        );
        let line = verdict.line(Path::new("/elsewhere/gate"));
        assert!(
            line.starts_with("the whole CLI suite passed on this tree at 2026-11-27 05:12 in 643 s, in /work/loveletter-one-pen, but the run used another toolchain"),
            "{line}"
        );
        assert!(line.ends_with(". So it runs again"), "{line}");

        let mut then = record();
        then.surroundings.system = "Darwin 27.1.0 arm64".to_owned();
        assert!(refusal(&judged(then, &now)).contains("the system has changed since"));

        // A record that came to another machine with a copy of the folder.
        let mut then = record();
        then.surroundings.machine = "2222-3333".to_owned();
        assert_eq!(
            refusal(&judged(then, &now)),
            "the run was on another machine"
        );

        let mut then = record();
        then.surroundings.switches = vec!["LOVELETTER_OCR=/somewhere/reader".to_owned()];
        assert_eq!(
            refusal(&judged(then, &now)),
            "the run had other switches in its environment (LOVELETTER_OCR=/somewhere/reader then, none now)"
        );
    }

    #[test]
    fn a_record_that_is_old_from_the_future_or_of_a_locked_screen_is_refused() {
        let now = surroundings();
        let mut old = record();
        old.finished_at = NOW - 30 * 3600;
        assert!(refusal(&judged(old, &now)).starts_with("that was 30 hours ago"));
        let mut day = record();
        day.finished_at = NOW - 23 * 3600;
        assert!(judged(day, &now).taken());

        let mut ahead = record();
        ahead.finished_at = NOW + 60;
        assert!(refusal(&judged(ahead, &now)).contains("in the future"));

        // A run on a locked screen read no text. It counts only while a
        // run now would read none either.
        let mut locked = record();
        locked.read_text = false;
        assert!(refusal(&judged(locked.clone(), &now)).contains("the screen was locked then"));
        let still_locked = judge(Ok(Some(locked)), None, TREE, &now, false, NOW);
        assert!(still_locked.taken());
        assert!(
            still_locked
                .line(Path::new("/work/loveletter-gate"))
                .contains("did not read")
        );
    }

    #[test]
    fn a_record_that_does_not_say_what_its_name_says_is_refused() {
        let now = surroundings();
        // A file copied to another tree's name.
        let mut renamed = record();
        renamed.tree = "aaaaaaaaaaaabbbbbbbbbbbbccccccccccccdddd".to_owned();
        assert!(refusal(&judged(renamed, &now)).contains("names the tree aaaaaaaaaaaa"));
        let mut failed = record();
        failed.result = "test result: FAILED. 961 passed; 1 failed".to_owned();
        assert!(refusal(&judged(failed, &now)).contains("does not say that the tests passed"));
        let mut form = record();
        form.form = FORM + 1;
        assert!(refusal(&judged(form, &now)).contains("another form"));
        let unreadable = judge(Err("x.json: EOF".to_owned()), None, TREE, &now, true, NOW);
        assert!(!unreadable.taken());
        assert!(
            unreadable
                .line(Path::new("/work/loveletter-gate"))
                .contains("cannot be read (x.json: EOF)")
        );
    }

    fn whole_and_clean() -> Seen {
        Seen {
            filters: Vec::new(),
            passed: true,
            tree_before: TREE.to_owned(),
            tree_after: TREE.to_owned(),
            changes_before: String::new(),
            changes_after: String::new(),
            builds_elsewhere: None,
        }
    }

    #[test]
    fn only_a_whole_run_that_passed_on_a_committed_tree_is_recorded() {
        assert_eq!(not_recorded(&whole_and_clean()), None);
        let why = |change: fn(&mut Seen)| {
            let mut seen = whole_and_clean();
            change(&mut seen);
            not_recorded(&seen).unwrap_or_else(|| panic!("this run was recorded: {seen:?}"))
        };
        assert_eq!(
            why(|s| s.filters = vec!["readme::".to_owned()]),
            "it ran only the tests named (readme::), not the whole suite"
        );
        assert_eq!(why(|s| s.passed = false), "the suite failed");
        let dirty = why(|s| {
            s.changes_before = " M a.rs\n?? b.rs\n M c.rs\n M d.rs\n M e.rs".to_owned();
        });
        assert!(
            dirty.contains(
                "not committed when the run started (M a.rs, ?? b.rs, M c.rs and 2 more)"
            ),
            "{dirty}"
        );
        assert!(
            why(|s| s.changes_after = " M a.rs".to_owned())
                .contains("files changed while the suite ran (M a.rs)")
        );
        assert!(
            why(|s| s.tree_after = "another".to_owned())
                .contains("a commit moved the tree while the suite ran")
        );
        assert!(
            why(|s| s.builds_elsewhere = Some("/work/loveletter/target".to_owned()))
                .contains("may have run another checkout's build")
        );
        assert!(
            why(|s| {
                s.tree_before = String::new();
                s.tree_after = String::new();
            })
            .contains("git could not name the tree")
        );
    }

    #[test]
    fn a_record_is_read_back_as_written_and_old_ones_go() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = dir.path().join("loveletter").join("suite-passed");
        assert_eq!(read_record(&dir, TREE), Ok(None));
        let mut old = record();
        old.tree = "aaaaaaaaaaaabbbbbbbbbbbbccccccccccccdddd".to_owned();
        old.finished_at = NOW - 2 * COUNTS_FOR.as_secs();
        write_record(&dir, &old).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(read_record(&dir, &old.tree), Ok(Some(old.clone())));
        // The next record takes the place of the one that no longer counts.
        write_record(&dir, &record()).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(read_record(&dir, TREE), Ok(Some(record())));
        assert_eq!(read_record(&dir, &old.tree), Ok(None));
        assert_eq!(records(&dir), [record()]);
        // Half a file is an error in words, not a missing record.
        std::fs::write(record_path(&dir, TREE), "{").unwrap_or_else(|e| panic!("{e}"));
        assert!(read_record(&dir, TREE).is_err());
    }

    #[test]
    fn the_switches_are_the_variables_that_change_a_build_or_a_test() {
        let vars = [
            ("PATH", "/bin"),
            ("RUSTFLAGS", "-C debuginfo=0"),
            ("LOVELETTER_NO_REVIEW_CACHE", "1"),
            ("CARGO_PROFILE_DEV_OPT_LEVEL", "1"),
            ("CARGO_MANIFEST_DIR", "/work/loveletter/xtask"),
            ("CARGO_TARGET_DIR", "/work/target"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()));
        assert_eq!(
            switches(vars.into_iter()),
            [
                "CARGO_PROFILE_DEV_OPT_LEVEL=1",
                "CARGO_TARGET_DIR=/work/target",
                "LOVELETTER_NO_REVIEW_CACHE=1",
                "RUSTFLAGS=-C debuginfo=0",
            ]
        );
    }

    #[test]
    fn a_run_says_its_time_and_its_cores() {
        assert_eq!(
            took(600.0, Some(4200.0)),
            "600 s (4200 s of processor, 7.0 cores busy)"
        );
        assert_eq!(took(600.4, None), "600 s");
    }

    #[test]
    fn the_records_lie_in_the_git_folder_that_every_worktree_shares() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        // The copy of the tree in the container or a VM is no repository.
        if !root.join(".git").exists() {
            return;
        }
        let dir = records_dir(&root).unwrap_or_else(|e| panic!("{e:#}"));
        assert!(dir.is_absolute(), "{}", dir.display());
        assert!(
            dir.ends_with("loveletter/suite-passed"),
            "{}",
            dir.display()
        );
        // The folder above them is the repository's own `.git`, not the
        // worktree's file of that name and not a folder of the tree.
        let git_folder = dir
            .parent()
            .and_then(Path::parent)
            .unwrap_or_else(|| panic!("{}", dir.display()));
        assert!(
            git_folder.join("objects").is_dir(),
            "{}",
            git_folder.display()
        );
    }
}
