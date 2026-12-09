//! Keep a cargo target directory small: delete the build outputs that no
//! build will use again.
//!
//! Cargo never deletes anything. Every change of toolchain, profile or flags
//! leaves the previous copy of each crate and test binary behind under a new
//! hash, and the incremental caches grow with every edit. The prune works
//! in each profile directory (`debug`, `release`, `<triple>/debug`, the test
//! commands' instrumented build in `instrumented/debug`…). There it groups
//! the outputs by crate or test name. It keeps the newest copy of each name,
//! with any other copy made in the same sitting. (One build legitimately
//! makes two copies of some crates: one for build scripts and one for the
//! program, or one with a feature and one without.) It deletes every older
//! copy, unless a copy that it keeps depends on it. It deletes `incremental/`
//! entirely, and also the coverage profiles left at the top of the target
//! directory. It deletes the records of failed UI scenarios
//! (`target/coverage/failed` and `came-and-went`) that are two weeks old.
//!
//! Cargo calls one build of one crate or test a unit. For every unit, cargo
//! writes a fingerprint (`.fingerprint/<package>-<hash>/*.json`), and the
//! folder name carries the same hash as the unit's outputs. Each fingerprint
//! lists the fingerprints of the units that it was built against, and the
//! file beside it holds its own hash. The prune follows these lists from the
//! copies that it keeps, and keeps every unit that it reaches. Age cannot
//! tell these apart: a dependency that every build reuses keeps the files
//! of the day that it was built.
//!
//! The newest copy of a name can still be of no use. A dependency that it
//! was built against is gone when no finished unit with outputs carries the
//! fingerprint that its own fingerprint names. An earlier prune deleted the
//! dependency, or cargo built it again with other settings. Cargo then
//! builds the copy again before any build uses it, and a backtrace through
//! the copy finds no line numbers for that dependency. So the prune deletes
//! such a copy with the older copies, and then every copy built against it.
//! A copy that no fingerprint folder describes goes too, since cargo builds
//! it again as well. A unit can only be built against units in its own
//! profile directory, or, in a build for another platform, in the host's.
//! The prune looks for a dependency there and nowhere else:
//! `target/instrumented` is a target directory of its own, and its crates
//! from crates.io carry the same fingerprints as those in `target/debug`.
//! `cargo xtask` builds xtask in `target/xtask`, a target directory of its
//! own too.
//!
//! All of this describes the layout of cargo up to 1.99. Since 1.100,
//! cargo keeps each unit in a folder of its own
//! (`build/<package>/<hash>/{fingerprint,out}`), and writes nothing to
//! `deps` or `.fingerprint`. In a profile directory of that layout the
//! prune deletes `incremental/` and what an older cargo left (`deps`,
//! `.fingerprint`, the build scripts' folders), which no build reads
//! again. A unit is then one folder, and the same rules apply to folders:
//! the newest copy of each name stays (a package with what the unit
//! builds, as its fingerprint names it), with the copies of the same
//! sitting and every unit that a kept one was built against; the older
//! copies go. The programs at the top all stay, because no copy in `deps`
//! says any more which of them a build still makes.
//!
//! A copy stays while cargo builds one of its dependencies, and after a
//! build of that dependency failed. Cargo empties a unit's fingerprint when
//! it begins to build the unit again, so the prune cannot read which
//! fingerprint the dependency carries. A fingerprint names a dependency by
//! its package, not by its folder. So the copy stays when any library or
//! build script of that package is in this state and still has its files,
//! or sits in a profile directory that a build holds.
//!
//! A copy that the prune keeps can still hold object files that nothing
//! reads. On macOS, rustc keeps the object files (`.rcgu.o`) beside a
//! unit's outputs, because a program's line numbers stay in them: the
//! program records the path of each of its own object files, and a
//! backtrace reads file and line numbers from there. For its libraries,
//! the program records the object files inside their rlibs (as
//! `libfoo-….rlib(foo-….rcgu.o)`), and a backtrace reads them there. So a
//! library's loose object files repeat what its rlib holds, and the prune
//! deletes all of them once the library's build has finished. A unit that
//! also makes a program or a shared library keeps its object files, since
//! that output records them by path.
//!
//! A program can also hold the object files of its earlier builds. When
//! cargo builds a unit again under the same hash, rustc names the new
//! object files with a new mark (the last part of the name before
//! `.rcgu.o`) and leaves the old ones. An incremental build reuses the
//! object files that did not change: rustc links each one from its cache
//! under the new mark, and the file keeps the time of the build that first
//! wrote it. So the age of a file cannot tell the builds apart, but the
//! mark can. The prune finds the mark of a unit's latest build on the
//! object files written since that build began (`invoked.timestamp` in the
//! unit's fingerprint folder). Then it deletes the program's object files
//! that carry any other mark. A build that reuses
//! every object file writes none, as when only a crate that it depends on
//! changed, so its mark cannot be told. The system notes the time of every
//! link on the file itself (its change time), and no program can set that
//! time back. So the prune also deletes the object files that nothing has
//! written or linked since the build began.
//!
//! The prune never deletes a file from under a running compile. Before it
//! reads a profile directory, it takes cargo's own lock files there, in the
//! order that cargo takes them, and holds them until it has pruned that
//! directory. A build that starts meanwhile waits for the prune, as it
//! would wait for another build. A build for another platform also holds
//! its host's directory, so the prune locks and prunes the two together.
//! It holds no other directory's locks at the same time.
//!
//! When a build holds a profile directory, `cargo xtask prune` leaves that
//! directory alone and says so. A gate with room above its floor on the
//! disk prunes nothing itself: it reads the free space off `df` and goes on
//! at once. For each group of profile directories, it starts a prune in the
//! background (`prune_in_background`), whether a build holds the group or
//! not. That prune waits for a build that holds the group to end, as cargo
//! waits for a build directory, and then prunes the group. A group that the
//! gate builds in itself also waits for the gate to end. So the background
//! prune never holds a lock that the gate's own build needs, and never
//! deletes a file that the gate is about to use. A gate short of room
//! prunes the free directories itself first, and then waits for the held
//! ones. It stops waiting after `GATE_WAIT` in all, so a long build cannot
//! hold up a gate for ever. `cargo test` gives the lock up once it has
//! compiled, so a held lock is usually short.
//!
//! Cargo copies each program to the top of its profile directory
//! (`target/debug/loveletter`), and the prune keeps these copies, because a
//! person or a script may still run them. A program whose source is gone
//! stays there for ever, though: no build makes it again, and nothing else
//! deletes it. So a gate short of room deletes a program at the top that
//! no build has made for two weeks, when no copy in `deps` or `examples`
//! carries its name. A prune by hand keeps such programs and lists them.
//!
//! The prune also leaves the object files of a unit alone when the unit's
//! last build did not finish. Cargo empties a unit's fingerprint when it
//! decides to build the unit again, and fills it when the build ends.
//!
//! A fingerprint folder whose unit has no outputs left only makes cargo
//! build the unit again. In a directory that the prune holds, no build is
//! filling such a folder, so the prune deletes it. These folders come from
//! builds that stopped or failed, and from earlier prunes. Two kinds of
//! folders stay: rustdoc writes its pages to `target/doc`, and cargo names
//! a shared library of the workspace without a hash.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use crate::file_metadata::{changed, disk_bytes, other_names};

use anyhow::{Context, Result};

thread_local! {
    /// Where the prune on this thread writes what it does: the log of a
    /// prune in the background, or else the standard error.
    static LOG: RefCell<Option<File>> = const { RefCell::new(None) };
}

/// Write one line of what the prune does: to the log of a prune in the
/// background, or else to the standard error. The line is written whole, in
/// one call: a reader of the log (a gate watching its prune, or a test) can
/// then never see half of it and a newline only later.
fn say_line(line: std::fmt::Arguments) {
    let text = format!("{line}\n");
    LOG.with_borrow_mut(|log| match log {
        // A line that cannot be written to the log is lost; the prune
        // itself goes on.
        Some(file) => file.write_all(text.as_bytes()).unwrap_or(()),
        None => eprint!("{text}"),
    });
}

macro_rules! say {
    ($($arg:tt)*) => { say_line(format_args!($($arg)*)) };
}

/// Copies made this close to the newest copy of the same name belong to the
/// same sitting and are kept.
const SAME_SITTING: Duration = Duration::from_secs(2 * 60 * 60);

/// The lock files that cargo holds while it builds into a profile
/// directory, in the order that cargo 1.99 takes them. Cargo takes
/// `.cargo-build-lock` exclusively, then `.cargo-lock` shared (older cargos
/// take it exclusively), then `.cargo-artifact-lock` exclusively. The prune
/// takes each one exclusively, in the same order. So the prune waits behind
/// a build, a build waits behind the prune, and neither holds a lock that
/// the other is waiting for.
const CARGO_LOCKS: [&str; 3] = [".cargo-build-lock", ".cargo-lock", ".cargo-artifact-lock"];

/// How long a gate short of room waits, in all, for the builds that hold
/// profile directories, before it leaves them for the next gate.
const GATE_WAIT: Duration = Duration::from_secs(5 * 60);

/// How long a prune in the background waits for the build that holds its
/// profile directory, before it leaves the directory for the next gate. It
/// keeps nobody waiting, so it can wait longer than a gate: the longest
/// hold seen on this Mac was 143 s.
const BACKGROUND_WAIT: Duration = Duration::from_secs(60 * 60);

/// The folder in a target directory that holds the logs of the prunes in
/// the background, one per profile directory.
const BACKGROUND_LOGS: &str = "prune";

/// What one prune deleted (or, in a dry run, would delete), for the report.
#[derive(Debug, Default)]
pub struct Pruned {
    pub freed_bytes: u64,
    pub removed_entries: u64,
    pub busy_profiles: Vec<PathBuf>,
    /// Older or unused copies that stay because a kept copy depends on them.
    pub kept_bytes: u64,
    pub kept_entries: u64,
    /// A fingerprint that could not be read. Without it the prune cannot
    /// tell what the kept copies depend on, so it deletes older copies by
    /// name alone, as it did before it read fingerprints, and keeps every
    /// unused one.
    pub unreadable: Option<PathBuf>,
    /// The part of `freed_bytes` and `removed_entries` that came from the
    /// object files of earlier builds of a kept unit.
    pub replaced_bytes: u64,
    pub replaced_entries: u64,
    /// The part of `freed_bytes` and `removed_entries` that came from the
    /// loose object files of libraries, whose rlibs hold the same code.
    pub in_rlib_bytes: u64,
    pub in_rlib_entries: u64,
    /// The part of `freed_bytes` and `removed_entries` that came from the
    /// newest copies that cargo cannot use as they are: a dependency that
    /// they were built against is gone, or no fingerprint describes them.
    pub unusable_bytes: u64,
    pub unusable_entries: u64,
    /// The part of `freed_bytes` and `removed_entries` that came from
    /// fingerprint folders whose units had no outputs before this prune.
    pub fingerprint_bytes: u64,
    pub fingerprint_entries: u64,
    /// The part of `freed_bytes` and `removed_entries` that came from the
    /// programs at the top of a profile directory that no build makes any
    /// more, with their dependency-info files.
    pub programs_bytes: u64,
    pub programs_entries: u64,
    /// The part of `freed_bytes` and `removed_entries` that came from the
    /// folders of cargo's older layout (`deps`, `.fingerprint`, and the
    /// build scripts' folders) in a profile directory that cargo 1.100 or
    /// newer builds in.
    pub old_layout_bytes: u64,
    pub old_layout_entries: u64,
    /// The programs at the top of a profile directory that no build makes
    /// any more and that this prune kept. A gate short of room deletes them.
    pub old_programs: Vec<OldProgram>,
    /// Count what would go, and delete nothing.
    dry_run: bool,
    /// The prune waited for the builds that held profile directories, as a
    /// gate's prune does. The directories in `busy_profiles` were still
    /// held when it stopped waiting.
    waited: bool,
    /// Files with more than one name, by device and inode: how many of
    /// their names the prune removed, out of how many they had.
    linked: HashMap<(u64, u64), (u64, u64)>,
}

impl Pruned {
    /// Delete a file or a directory and count it; a dry run only counts it.
    fn remove(&mut self, path: &Path) -> Result<()> {
        self.count_freed(path);
        self.removed_entries += 1;
        if self.dry_run {
            return Ok(());
        }
        let removed = if path.is_dir() {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        };
        match removed {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e).with_context(|| format!("remove {}", path.display())),
        }
    }

    /// Add the room that removing `path` gives back. A file with several
    /// names gives back its room only when its last name goes: rustc links
    /// a reused object file under each new mark, and into its incremental
    /// cache. The prune counts each name before it removes it, so a dry
    /// run and a real run count the same.
    fn count_freed(&mut self, path: &Path) {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return;
        };
        if meta.is_dir() {
            for entry in fs::read_dir(path).into_iter().flatten().flatten() {
                self.count_freed(&entry.path());
            }
            self.freed_bytes += disk_bytes(&meta);
            return;
        }
        let Some((key, count)) = other_names(&meta) else {
            self.freed_bytes += disk_bytes(&meta);
            return;
        };
        let names = self.linked.entry(key).or_insert((0, count));
        names.0 += 1;
        if names.0 == names.1 {
            self.freed_bytes += disk_bytes(&meta);
        }
    }
}

/// A program at the top of a profile directory that no build makes any
/// more: no copy in `deps` or `examples` carries its name, and no build has
/// made it for two weeks.
#[derive(Debug, Clone)]
pub struct OldProgram {
    pub path: PathBuf,
    /// The room that the program and its dependency-info file (`name.d`)
    /// take on the disk.
    pub bytes: u64,
    pub modified: SystemTime,
}

/// What a prune does with the programs at the top of a profile directory
/// that no build makes any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OldPrograms {
    /// Leave them alone, and do not look for them: a gate with room, and a
    /// prune in the background.
    Ignore,
    /// Keep them and list them, as a prune by hand does. They were made
    /// before this time.
    List(SystemTime),
    /// Delete them, as a gate short of room does. They were made before
    /// this time.
    Delete(SystemTime),
}

/// A group of profile directories, as `profile_groups` makes them, in
/// which a build held one or more when the prune came to it.
#[derive(Debug)]
struct Held {
    group: Vec<PathBuf>,
    /// The directories of the group that a build held.
    busy: Vec<PathBuf>,
}

impl Held {
    /// The held directories in words: "target/debug and target/release".
    fn names(&self) -> String {
        let names: Vec<String> = self.busy.iter().map(|p| p.display().to_string()).collect();
        names.join(" and ")
    }
}

/// Prune every profile directory under `target` that no build holds, as
/// `cargo xtask prune` does, and say what was deleted. The directories that
/// a build holds stay as they are. The prune lists the programs at the top
/// of a profile directory that no build makes any more, and keeps them.
pub fn prune_and_report(target: &Path) -> Result<Pruned> {
    let started = Instant::now();
    let programs = unused_before(target).map_or(OldPrograms::Ignore, OldPrograms::List);
    let (pruned, _) = prune_free(target, None, programs, false, false)?;
    report_notes(&pruned);
    let now = format!("It now holds {}.", human(size_of(target)));
    report(target, &pruned, started.elapsed(), &now);
    for line in old_programs_lines(&pruned.old_programs) {
        say!("{line}");
    }
    Ok(pruned)
}

/// Say what a prune freed in `place` (a target or a profile directory) and
/// how long it took. `now` closes the line: how much `place` holds now, or,
/// for a gate, how much room the disk has. A gate reads the room off `df`,
/// because adding up the size of a build folder walks every file in it.
fn report(place: &Path, pruned: &Pruned, took: Duration, now: &str) {
    let kept = if pruned.kept_entries > 0 {
        format!(
            " It kept {} ({} entries) of older copies that the kept builds depend on.",
            human(pruned.kept_bytes),
            pruned.kept_entries
        )
    } else {
        String::new()
    };
    say!(
        "prune: {} freed {} ({} entries) in {}.{}{kept} {now}",
        place.display(),
        human(pruned.freed_bytes),
        pruned.removed_entries,
        took_words(took),
        parts_note(pruned, "were"),
    );
}

/// The lines that list the programs at the top of the profile directories
/// that no build makes any more; none when there are none.
fn old_programs_lines(programs: &[OldProgram]) -> Vec<String> {
    if programs.is_empty() {
        return Vec::new();
    }
    let bytes: u64 = programs.iter().map(|p| p.bytes).sum();
    let (these, them) = match programs.len() {
        1 => ("this program".to_owned(), "it"),
        n => (format!("these {n} programs"), "them"),
    };
    let mut lines = vec![format!(
        "prune: no build has made {these} at the top of the build folders for two weeks, and no copy of {them} is left in deps or examples ({} in all). The prune keeps {them}, because a person may still run {them}. A gate short of room deletes {them}. Delete by hand what nobody runs:",
        human(bytes)
    )];
    let now = SystemTime::now();
    let mut programs: Vec<&OldProgram> = programs.iter().collect();
    programs.sort_by(|a, b| a.path.cmp(&b.path));
    for program in programs {
        let days = now
            .duration_since(program.modified)
            .unwrap_or_default()
            .as_secs()
            / (24 * 60 * 60);
        lines.push(format!(
            "  {} ({}, built {days} days ago)",
            program.path.display(),
            human(program.bytes)
        ));
    }
    lines
}

/// A short duration in words, to a tenth of a second below ten seconds:
/// "0.4 s", "12 s", "1 min 5 s".
fn took_words(duration: Duration) -> String {
    if duration < Duration::from_secs(10) {
        format!("{:.1} s", duration.as_secs_f64())
    } else {
        duration_words(duration)
    }
}

/// The sentences that say how much of what the prune frees comes from
/// copies that cargo cannot use and from object files, each after a space;
/// empty when none does. `verb` is "were" after a prune and "are" in a dry
/// run.
fn parts_note(pruned: &Pruned, verb: &str) -> String {
    let mut parts = Vec::new();
    if pruned.unusable_entries > 0 {
        parts.push(format!(
            "{} ({} entries) {verb} newest copies that cargo would build again before using them, because a crate that they were built against is gone or cargo kept no fingerprint for them.",
            human(pruned.unusable_bytes),
            pruned.unusable_entries
        ));
    }
    if pruned.in_rlib_entries > 0 {
        parts.push(format!(
            "{} ({} entries) {verb} loose object files of libraries, whose rlibs hold the same code.",
            human(pruned.in_rlib_bytes),
            pruned.in_rlib_entries
        ));
    }
    if pruned.replaced_entries > 0 {
        parts.push(format!(
            "{} ({} entries) {verb} object files of earlier builds of crates and tests that were built again.",
            human(pruned.replaced_bytes),
            pruned.replaced_entries
        ));
    }
    if pruned.old_layout_entries > 0 {
        parts.push(format!(
            "{} ({} entries) {verb} folders that an older cargo left, which cargo 1.100 and newer do not read.",
            human(pruned.old_layout_bytes),
            pruned.old_layout_entries
        ));
    }
    if pruned.fingerprint_entries > 0 {
        parts.push(format!(
            "{} ({} entries) {verb} fingerprint folders of builds whose files were already gone.",
            human(pruned.fingerprint_bytes),
            pruned.fingerprint_entries
        ));
    }
    if parts.is_empty() {
        return String::new();
    }
    format!(" Of that, {}", parts.join(" "))
}

/// The sentence that says how much of what a gate short of room frees
/// comes from the programs at the top of the profile directories, after a
/// space; empty when none does.
fn programs_note(pruned: &Pruned, verb: &str) -> String {
    if pruned.programs_entries == 0 {
        return String::new();
    }
    format!(
        " Of that, {} ({} entries) {verb} programs at the top of the build folders that no build has made for two weeks, with no copy left in deps or examples.",
        human(pruned.programs_bytes),
        pruned.programs_entries
    )
}

/// Say what the prune would delete, and what a gate short of room would
/// delete on top, and delete nothing.
pub fn dry_run_and_report(target: &Path) -> Result<()> {
    let before = unused_before(target);
    let programs = before.map_or(OldPrograms::Ignore, OldPrograms::List);
    let (plain, _) = prune_free(target, None, programs, true, false)?;
    report_notes(&plain);
    println!(
        "prune --dry-run: in {}, the prune would free {} ({} entries).{} It would keep {} ({} entries) of older copies that the kept builds depend on.",
        target.display(),
        human(plain.freed_bytes),
        plain.removed_entries,
        parts_note(&plain, "are"),
        human(plain.kept_bytes),
        plain.kept_entries,
    );
    for line in old_programs_lines(&plain.old_programs) {
        println!("{line}");
    }
    if let Some(before) = before {
        let short = prune_unused(target, Some(before), true)?;
        println!(
            "A gate short of room would also free {} ({} entries) that no build has used for two weeks.{} It would keep {} ({} entries) of older or unused copies that the builds of those two weeks depend on.",
            human(short.freed_bytes.saturating_sub(plain.freed_bytes)),
            short.removed_entries.saturating_sub(plain.removed_entries),
            programs_note(&short, "are"),
            human(short.kept_bytes),
            short.kept_entries,
        );
    }
    Ok(())
}

/// Report the profile directories that a build held, and a fingerprint
/// that could not be read.
fn report_notes(pruned: &Pruned) {
    for busy in &pruned.busy_profiles {
        if pruned.waited {
            say!(
                "prune: a running build still held {} when the prune stopped waiting, so nothing was removed there; the next gate prunes it",
                busy.display()
            );
        } else {
            say!(
                "prune: {} is in use by a running build, so nothing was removed there. Run the prune again when the build ends, or let the next gate prune it: a gate prunes it once the build ends",
                busy.display()
            );
        }
    }
    if let Some(path) = &pruned.unreadable {
        say!(
            "prune: the fingerprint {} could not be read, so the prune cannot tell what the kept builds depend on. It goes by name alone for older copies and keeps every unused one",
            path.display()
        );
    }
}

/// Prune every profile directory under `target`, and leave alone the ones
/// that a build holds. With `unused_before`, it also deletes every copy of a
/// crate or test whose newest copy was built before that time, unless a
/// kept copy depends on it. The newest copy of a name stays otherwise, so a
/// name that no build makes any more would stay for ever: the plain debug
/// build that the macOS VM made before its suite ran instrumented held 3 GB
/// of its disk a month later. With `unused_before`, the programs at the top
/// of a profile directory that no build has made since then go too, when no
/// copy in `deps` or `examples` carries their names.
fn prune_unused(target: &Path, unused_before: Option<SystemTime>, dry_run: bool) -> Result<Pruned> {
    prune_target(target, unused_before, dry_run, None)
}

/// Prune every profile directory under `target`, as `prune_unused` does.
/// With `wait_until`, the prune first prunes the directories that no build
/// holds. Then it waits for each held one until that time at most, and
/// prunes it once the build ends.
fn prune_target(
    target: &Path,
    unused_before: Option<SystemTime>,
    dry_run: bool,
    wait_until: Option<Instant>,
) -> Result<Pruned> {
    let programs = unused_before.map_or(OldPrograms::Ignore, OldPrograms::Delete);
    let (mut pruned, held) = prune_free(
        target,
        unused_before,
        programs,
        dry_run,
        wait_until.is_some(),
    )?;
    if let Some(deadline) = wait_until {
        pruned.waited = true;
        for held in held {
            wait_and_prune(&mut pruned, held, unused_before, programs, deadline)?;
        }
    }
    Ok(pruned)
}

/// Prune the profile directories under `target` that no build holds, and
/// the coverage profiles at the top. With `hold_back`, the prune leaves
/// whole every group of directories in which a build holds one, and returns
/// these groups, to be waited for. Without it, the prune deletes nothing in
/// a held directory, but prunes the free ones of its group.
fn prune_free(
    target: &Path,
    unused_before: Option<SystemTime>,
    programs: OldPrograms,
    dry_run: bool,
    hold_back: bool,
) -> Result<(Pruned, Vec<Held>)> {
    let mut pruned = Pruned {
        dry_run,
        ..Pruned::default()
    };
    let mut held_back = Vec::new();
    if !target.is_dir() {
        return Ok((pruned, held_back));
    }
    // Coverage profiles that cargo-llvm-cov leaves at the top once its report
    // is written (thousands per run, half a megabyte each). The next coverage
    // run deletes them before it starts anyway.
    for entry in fs::read_dir(target)?.flatten() {
        if entry.path().extension().is_some_and(|e| e == "profraw") {
            pruned.remove(&entry.path())?;
        }
    }
    // The first runs of the UI scenarios that failed (see
    // `scenario_records`). A record that no failure has replaced for two
    // weeks goes; a fault that still comes writes a new one.
    if let Some(before) = SystemTime::now().checked_sub(UNUSED_FOR) {
        for record in crate::scenario_records::older_than(&target.join("coverage"), before) {
            pruned.remove(&record)?;
        }
    }
    for group in profile_groups(&profile_dirs(target)) {
        let locks = lock_group(&group, None)?;
        if hold_back && locks.iter().any(Option::is_none) {
            let busy: Vec<PathBuf> = group
                .iter()
                .zip(&locks)
                .filter(|(_, held)| held.is_none())
                .map(|(profile, _)| profile.clone())
                .collect();
            held_back.push(Held { group, busy });
            continue;
        }
        prune_group(&mut pruned, &group, locks, unused_before, programs)?;
    }
    Ok((pruned, held_back))
}

/// Wait for the build that holds a group of profile directories, until
/// `deadline` at most, and prune the group once the build ends. Say that
/// the prune waits, and for how long it waited. Returns how long it waited.
fn wait_and_prune(
    pruned: &mut Pruned,
    held: Held,
    unused_before: Option<SystemTime>,
    programs: OldPrograms,
    deadline: Instant,
) -> Result<Duration> {
    pruned.waited = true;
    let started = Instant::now();
    let left = deadline.saturating_duration_since(started);
    if !left.is_zero() {
        say!(
            "prune: a running build holds {}, so the prune waits for it to end, for at most {}",
            held.names(),
            duration_words(left)
        );
    }
    let locks = lock_group(&held.group, Some(deadline))?;
    let waited = started.elapsed();
    if locks.iter().all(Option::is_some) {
        say!(
            "prune: {} is free after {}, and the prune goes on there",
            held.names(),
            duration_words(waited)
        );
    }
    prune_group(pruned, &held.group, locks, unused_before, programs)?;
    Ok(waited)
}

/// Prune one group of profile directories, as `profile_groups` makes them.
/// `locks` holds each directory's cargo locks, or `None` for a directory
/// that a build holds: the prune reads its fingerprints, but deletes
/// nothing there. The locks go when the group is pruned. `programs` says
/// what to do with the programs at the top of each directory that no build
/// makes any more.
fn prune_group(
    pruned: &mut Pruned,
    profiles: &[PathBuf],
    locks: Vec<Option<Vec<File>>>,
    unused_before: Option<SystemTime>,
    programs: OldPrograms,
) -> Result<()> {
    let mut busy = HashSet::new();
    // The profile directories that cargo 1.100 or newer builds in.
    let mut new_layout = HashSet::new();
    let mut outputs: Vec<(Unit, Output)> = Vec::new();
    let mut left_over: HashMap<PathBuf, LeftOver> = HashMap::new();
    for (index, (profile, held)) in profiles.iter().zip(&locks).enumerate() {
        if held.is_none() {
            pruned.busy_profiles.push(profile.clone());
            busy.insert(index);
            continue;
        }
        let incremental = profile.join("incremental");
        if in_the_new_layout(profile) {
            // What an older cargo left beside the units is read by no
            // build, and it goes. The units themselves are judged below
            // like the copies of the older layout: each is one folder.
            if incremental.is_dir() {
                pruned.remove(&incremental)?;
            }
            let (freed, removed) = (pruned.freed_bytes, pruned.removed_entries);
            for left in old_layout_folders(profile) {
                pruned.remove(&left)?;
            }
            pruned.old_layout_bytes += pruned.freed_bytes - freed;
            pruned.old_layout_entries += pruned.removed_entries - removed;
            new_layout.insert(index);
            for output in unit_outputs(profile, unused_before) {
                outputs.push(((index, output.hash.clone()), output));
            }
            continue;
        }
        let started = finished_builds(profile);
        for dir in ["deps", "examples"] {
            left_over.extend(left_over_objects(&profile.join(dir), &started));
        }
        if incremental.is_dir() {
            pruned.remove(&incremental)?;
        }
        for dir in ["deps", "examples", "build"] {
            let dir = profile.join(dir);
            if dir.is_dir() {
                for output in outputs_in(&dir, unused_before)? {
                    outputs.push(((index, output.hash.clone()), output));
                }
            }
        }
    }
    // The units that the kept copies depend on, directly or through others.
    // A running build may need any unit, so its units count as kept. `None`
    // when a fingerprint cannot be read.
    let mut in_use: Option<HashSet<Unit>> = None;
    // The copies that cargo would build again before any build used them.
    let mut unusable: HashSet<Unit> = HashSet::new();
    if !outputs.is_empty() {
        match Dependencies::read(profiles) {
            Ok(dependencies) => {
                let hosts = host_profiles(profiles);
                // A busy profile's outputs were not listed; its units count
                // as having them.
                let with_outputs: HashSet<&Unit> = outputs.iter().map(|(unit, _)| unit).collect();
                let has_outputs =
                    |unit: &Unit| busy.contains(&unit.0) || with_outputs.contains(unit);
                unusable = dependencies.built_against_gone(&hosts, &has_outputs, &busy);
                unusable.extend(
                    outputs
                        .iter()
                        .map(|(unit, _)| unit)
                        .filter(|unit| !dependencies.describes(unit))
                        .cloned(),
                );
                let kept = outputs
                    .iter()
                    .filter(|(unit, o)| o.verdict == Verdict::Keep && !unusable.contains(unit))
                    .map(|(unit, _)| unit.clone());
                let running = dependencies
                    .units()
                    .filter(|(index, _)| busy.contains(index))
                    .cloned()
                    .collect::<Vec<_>>();
                in_use = Some(dependencies.reached_from(kept.chain(running), &hosts));
            }
            Err(path) => pruned.unreadable = Some(path),
        }
    }
    // The units that still have outputs once the prune is done.
    let mut remaining: HashSet<&Unit> = HashSet::new();
    // The names that the copies left in `deps` and `examples` carry, by
    // profile directory, written as crate names (`_` for `-`).
    let mut carried: HashSet<(usize, String)> = HashSet::new();
    for (unit, output) in &outputs {
        let used = in_use.as_ref().is_some_and(|units| units.contains(unit));
        // A newest copy that cargo cannot use goes like an older copy.
        let made_unusable = output.verdict == Verdict::Keep && unusable.contains(unit);
        let verdict = if made_unusable {
            Verdict::Older
        } else {
            output.verdict
        };
        let delete = match verdict {
            Verdict::Keep => false,
            Verdict::Older => !used,
            Verdict::Unused => in_use.is_some() && !used,
        };
        if delete {
            let (freed, removed) = (pruned.freed_bytes, pruned.removed_entries);
            for path in &output.paths {
                pruned.remove(path)?;
            }
            if made_unusable {
                pruned.unusable_bytes += pruned.freed_bytes - freed;
                pruned.unusable_entries += pruned.removed_entries - removed;
            }
            continue;
        }
        let mut current: Vec<&PathBuf> = Vec::new();
        for path in &output.paths {
            let Some(why) = left_over.get(path) else {
                current.push(path);
                continue;
            };
            let freed = pruned.freed_bytes;
            pruned.remove(path)?;
            let bytes = pruned.freed_bytes - freed;
            match why {
                LeftOver::EarlierBuild => {
                    pruned.replaced_bytes += bytes;
                    pruned.replaced_entries += 1;
                }
                LeftOver::InRlib => {
                    pruned.in_rlib_bytes += bytes;
                    pruned.in_rlib_entries += 1;
                }
            }
        }
        if verdict != Verdict::Keep && used {
            pruned.kept_bytes += current.iter().map(|p| size_of(p)).sum::<u64>();
            pruned.kept_entries += current.len() as u64;
        }
        if !current.is_empty() {
            remaining.insert(unit);
            if !output.in_build {
                carried.insert((unit.0, output.name.replace('-', "_")));
            }
        }
    }
    if let OldPrograms::List(before) | OldPrograms::Delete(before) = programs {
        for (index, profile) in profiles.iter().enumerate() {
            // In the new layout no copy lies in `deps`, so the prune cannot
            // tell a program that a build still makes from one that none
            // does. It leaves them all.
            if busy.contains(&index) || new_layout.contains(&index) {
                continue;
            }
            for (path, modified) in top_programs(profile) {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if modified >= before || carried.contains(&(index, name.replace('-', "_"))) {
                    continue;
                }
                // Cargo writes the program's dependency-info file beside it.
                let info = path.with_extension("d");
                if matches!(programs, OldPrograms::Delete(_)) {
                    let (freed, removed) = (pruned.freed_bytes, pruned.removed_entries);
                    pruned.remove(&path)?;
                    if info.is_file() {
                        pruned.remove(&info)?;
                    }
                    pruned.programs_bytes += pruned.freed_bytes - freed;
                    pruned.programs_entries += pruned.removed_entries - removed;
                } else {
                    let bytes = size_of(&path) + size_of(&info);
                    pruned.old_programs.push(OldProgram {
                        path,
                        bytes,
                        modified,
                    });
                }
            }
        }
    }
    // A fingerprint folder whose unit has no outputs left only makes cargo
    // build the unit again. In a directory that the prune holds, no build is
    // filling one, so it goes: with the outputs that this prune deleted, or
    // because an earlier prune, or a build that stopped or failed, left it.
    let listed: HashSet<&Unit> = outputs.iter().map(|(unit, _)| unit).collect();
    for (index, profile) in profiles.iter().enumerate() {
        if busy.contains(&index) {
            continue;
        }
        let folders = match fs::read_dir(profile.join(".fingerprint")) {
            Ok(folders) => folders,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| format!("read {}", profile.display())),
        };
        let unhashed = unhashed_crates(&profile.join("deps"));
        for entry in folders.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some((package, hash, "")) = split_name(&name) else {
                continue;
            };
            let unit = (index, hash.to_owned());
            if remaining.contains(&unit) || outputs_elsewhere(&entry.path(), package, &unhashed) {
                continue;
            }
            let (freed, removed) = (pruned.freed_bytes, pruned.removed_entries);
            pruned.remove(&entry.path())?;
            if !listed.contains(&unit) {
                pruned.fingerprint_bytes += pruned.freed_bytes - freed;
                pruned.fingerprint_entries += pruned.removed_entries - removed;
            }
        }
    }
    drop(locks);
    Ok(())
}

/// Whether a unit's outputs lie where the prune does not look for them, so
/// that its fingerprint folder must stay. Rustdoc writes its pages to
/// `target/doc` (the fingerprint is `doc-…`). Cargo names a shared library
/// of the workspace without a hash (`deps/libfoo.dylib`), so its folder
/// carries a hash that no output carries.
fn outputs_elsewhere(folder: &Path, package: &str, unhashed: &HashSet<String>) -> bool {
    if unhashed.contains(&package.replace('-', "_")) {
        return true;
    }
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    files
        .map(|file| file.file_name())
        .any(|name| name.to_string_lossy().starts_with("doc-"))
}

/// The crates with outputs that carry no hash in `deps`: `libfoo.dylib` and
/// `foo.d` both give `foo`.
fn unhashed_crates(deps: &Path) -> HashSet<String> {
    let entries = fs::read_dir(deps).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if split_name(&name).is_some() {
                return None;
            }
            let dot = name.find('.')?;
            Some(unit_name(&name[..dot], &name[dot..]))
        })
        .collect()
}

/// The profile directories in the groups that the prune locks and prunes
/// together. A group is a directory with the builds for other platforms
/// that run their build scripts and macros from it, the host's first. Such
/// a build holds the host's directory too, and takes its locks first.
fn profile_groups(profiles: &[PathBuf]) -> Vec<Vec<PathBuf>> {
    let hosts = host_profiles(profiles);
    let root = |mut index: usize| {
        while let Some(host) = hosts[index] {
            index = host;
        }
        index
    };
    let mut groups: BTreeMap<usize, Vec<PathBuf>> = BTreeMap::new();
    for (index, profile) in profiles.iter().enumerate() {
        let group = groups.entry(root(index)).or_default();
        if root(index) == index {
            group.insert(0, profile.clone());
        } else {
            group.push(profile.clone());
        }
    }
    groups.into_values().collect()
}

/// A duration in words, to the second: "45 s", "4 min 30 s".
fn duration_words(duration: Duration) -> String {
    let seconds = (duration.as_millis() + 500) / 1000;
    match (seconds / 60, seconds % 60) {
        (0, seconds) => format!("{seconds} s"),
        (minutes, 0) => format!("{minutes} min"),
        (minutes, seconds) => format!("{minutes} min {seconds} s"),
    }
}

/// Whether cargo 1.100 or newer builds in `profile`. Since 1.100, cargo
/// keeps each unit in a folder of its own,
/// `build/<package>/<hash>/{fingerprint,out}`. Older cargos keep the outputs
/// of every unit together in `deps` and the fingerprints in `.fingerprint`.
fn in_the_new_layout(profile: &Path) -> bool {
    let Ok(packages) = fs::read_dir(profile.join("build")) else {
        return false;
    };
    packages
        .flatten()
        .any(|package| holds_units(&package.path()))
}

/// Whether `folder` is a package's folder in the new layout: one of the
/// folders in it holds a `fingerprint` folder.
fn holds_units(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|units| {
        units
            .flatten()
            .any(|unit| unit.path().join("fingerprint").is_dir())
    })
}

/// What an older cargo left in a profile directory of the new layout:
/// `deps`, `.fingerprint`, and each build script's folder
/// (`build/<package>-<hash>`). No build with cargo 1.100 or newer reads them.
fn old_layout_folders(profile: &Path) -> Vec<PathBuf> {
    let mut left: Vec<PathBuf> = ["deps", ".fingerprint"]
        .iter()
        .map(|name| profile.join(name))
        .filter(|folder| folder.is_dir())
        .collect();
    if let Ok(entries) = fs::read_dir(profile.join("build")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if matches!(split_name(&name), Some((_, _, ""))) && !holds_units(&entry.path()) {
                left.push(entry.path());
            }
        }
    }
    left.sort();
    left
}

/// The profile directories under `target`: every directory up to three
/// levels down that holds a `.fingerprint` directory, or that cargo 1.100
/// or newer builds in (`in_the_new_layout`).
fn profile_dirs(target: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut frontier = vec![(target.to_path_buf(), 0)];
    while let Some((dir, depth)) = frontier.pop() {
        if dir.join(".fingerprint").is_dir() || in_the_new_layout(&dir) {
            found.push(dir);
            continue;
        }
        if depth == 3 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                frontier.push((entry.path(), depth + 1));
            }
        }
    }
    found.sort();
    found
}

/// For each profile directory, the index of the host's profile directory
/// when the profile belongs to a build for another platform. Cargo builds
/// for another platform into `<target>/<platform>/<profile>`, and runs its
/// build scripts and macros from `<target>/<profile>`. A target directory
/// has cargo's record of the compiler (`.rustc_info.json`) at its top, and
/// a platform's directory has none. So `target/instrumented/debug` has no
/// host: `target/instrumented` is a target directory of its own.
fn host_profiles(profiles: &[PathBuf]) -> Vec<Option<usize>> {
    profiles
        .iter()
        .map(|profile| {
            let platform = profile.parent()?;
            if platform.join(".rustc_info.json").exists() {
                return None;
            }
            let host = platform.parent()?.join(profile.file_name()?);
            profiles.iter().position(|p| *p == host)
        })
        .collect()
}

/// Whether a unit in profile `user` can be built against a unit in profile
/// `carrier`: the same profile, or the host's.
fn can_use(hosts: &[Option<usize>], user: usize, carrier: usize) -> bool {
    user == carrier || hosts.get(user).copied().flatten() == Some(carrier)
}

/// Take the cargo locks of a group of profile directories, the host's
/// first, as `lock_profile` takes them: each directory's locks, or `None`
/// for a directory that a build still holds.
fn lock_group(group: &[PathBuf], deadline: Option<Instant>) -> Result<Vec<Option<Vec<File>>>> {
    group
        .iter()
        .map(|profile| lock_profile(profile, deadline))
        .collect()
}

/// Take every cargo lock of a profile directory, in cargo's order. Without
/// a deadline, take them only when no build holds them; with one, wait for
/// the build until then at most. `None` when a build still holds one; the
/// locks taken so far go then.
fn lock_profile(profile: &Path, deadline: Option<Instant>) -> Result<Option<Vec<File>>> {
    let mut held = Vec::new();
    for name in CARGO_LOCKS {
        let path = profile.join(name);
        // Cargo makes a lock file that is missing, and so does the prune: a
        // build that starts now finds the prune's lock and waits.
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .with_context(|| format!("open {}", path.display()))?;
        let locked =
            take_lock(file, deadline).with_context(|| format!("lock {}", path.display()))?;
        let Some(file) = locked else {
            return Ok(None);
        };
        held.push(file);
    }
    Ok(Some(held))
}

/// Take `file`'s lock and give the file back, holding it; `None` when a
/// build holds the lock. With a deadline, wait for the build as cargo
/// does, until then at most.
fn take_lock(file: File, deadline: Option<Instant>) -> std::io::Result<Option<File>> {
    if try_lock_for_a_moment(&file)? {
        return Ok(Some(file));
    }
    let Some(left) = deadline.map(|d| d.saturating_duration_since(Instant::now())) else {
        return Ok(None);
    };
    if left.is_zero() {
        return Ok(None);
    }
    // The standard library cannot wait for a lock with a time limit, so a
    // thread waits and hands the file back. When the deadline comes first,
    // the thread still takes the lock once the build ends. Nobody waits for
    // the file then, so it is dropped, and that lets the lock go.
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let locked = file.lock().map(|()| file);
        send.send(locked).ok();
    });
    match receive.recv_timeout(left) {
        Ok(locked) => locked.map(Some),
        Err(_) => Ok(None),
    }
}

/// How long a lock may stay taken before the prune counts it as a build's.
/// A process that starts another one shares all its open files with it
/// until the new process runs its own program, and their locks with them:
/// a lock that a thread lets go stays taken until then. A build holds its
/// lock for seconds.
const A_MOMENT: Duration = Duration::from_millis(50);

/// Take `file`'s lock, trying again for `A_MOMENT` while something holds
/// it; whether the lock is taken.
fn try_lock_for_a_moment(file: &File) -> std::io::Result<bool> {
    let until = Instant::now() + A_MOMENT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(true),
            Err(fs::TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(fs::TryLockError::WouldBlock) => return Ok(false),
            Err(fs::TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// When the newest build in `target` was made, read off the fingerprints that
/// cargo writes for every crate it builds; `None` with no build there.
fn newest_build(target: &Path) -> Option<SystemTime> {
    profile_dirs(target)
        .iter()
        .flat_map(|profile| {
            fs::read_dir(profile.join(".fingerprint"))
                .into_iter()
                .flatten()
        })
        .flatten()
        .map(|entry| newest_modification(&entry.path()))
        .max()
}

/// Before this time, a gate that is short of room counts a build as unused:
/// two weeks before the newest build in `target`.
fn unused_before(target: &Path) -> Option<SystemTime> {
    newest_build(target)?.checked_sub(UNUSED_FOR)
}

/// A unit: the index of its profile directory, and the hash that its
/// outputs and its fingerprint folder carry in their names.
type Unit = (usize, String);

/// The files that one unit left in one output directory (`deps`, `build` or
/// `examples`), and what the rules by name and by age say about them.
#[derive(Debug)]
struct Output {
    /// The crate or test that the copy belongs to, as `unit_name` gives it.
    name: String,
    hash: String,
    paths: Vec<PathBuf>,
    verdict: Verdict,
    /// The copy lies in `build`: a build script or a run of one, which no
    /// program at the top of the directory comes from.
    in_build: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// The newest copy of its name, or one made in the same sitting.
    Keep,
    /// Older than the newest copy of its name by more than a sitting.
    Older,
    /// The newest copy of a name that no build has made since the time given.
    Unused,
}

/// The copies in one output directory, grouped by name, each with its
/// verdict. With `unused_before`, every copy of a name whose newest copy is
/// older than that time is unused.
fn outputs_in(dir: &Path, unused_before: Option<SystemTime>) -> Result<Vec<Output>> {
    // (name, kind) -> hash -> (newest modification, entries)
    type Copies = BTreeMap<String, (SystemTime, Vec<PathBuf>)>;
    let mut groups: BTreeMap<(String, Kind), Copies> = BTreeMap::new();
    let mut kinds: BTreeMap<String, Kind> = BTreeMap::new();
    let mut entries: Vec<(String, String, PathBuf, SystemTime)> = Vec::new();
    for entry in fs::read_dir(dir)?.flatten() {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let Some((name, hash, rest)) = split_name(&file_name) else {
            continue;
        };
        let modified = newest_modification(&entry.path());
        let is_dir = entry.path().is_dir();
        let kind = kinds.entry(hash.to_owned()).or_insert(Kind::Metadata);
        if is_dir && entry.path().join("build-script-build").exists() {
            *kind = Kind::BuildScript;
        } else if *kind == Kind::Metadata && is_full_output(rest, is_dir) {
            *kind = Kind::Full;
        }
        entries.push((
            unit_name(name, rest),
            hash.to_owned(),
            entry.path(),
            modified,
        ));
    }
    for (name, hash, path, modified) in entries {
        let kind = kinds.get(&hash).copied().unwrap_or(Kind::Metadata);
        let copy = groups
            .entry((name, kind))
            .or_default()
            .entry(hash)
            .or_insert((SystemTime::UNIX_EPOCH, Vec::new()));
        copy.0 = copy.0.max(modified);
        copy.1.push(path);
    }
    let in_build = dir.file_name().is_some_and(|name| name == "build");
    Ok(judged(groups, unused_before, in_build))
}

/// The copies of each name, hash by hash with the time each was last
/// written and its files or folders.
type Copies = BTreeMap<String, (SystemTime, Vec<PathBuf>)>;

/// Each copy with its verdict: the newest of its name and those of the same
/// sitting stay, older ones are older, and with `unused_before` every copy
/// of a name whose newest copy is older than that time is unused.
fn judged(
    groups: BTreeMap<(String, Kind), Copies>,
    unused_before: Option<SystemTime>,
    in_build: bool,
) -> Vec<Output> {
    let mut outputs = Vec::new();
    for ((name, _), copies) in groups {
        let Some(newest) = copies.values().map(|(m, _)| *m).max() else {
            continue;
        };
        let unused = unused_before.is_some_and(|before| newest < before);
        for (hash, (modified, paths)) in copies {
            let age = newest.duration_since(modified).unwrap_or_default();
            let verdict = if age > SAME_SITTING {
                Verdict::Older
            } else if unused {
                Verdict::Unused
            } else {
                Verdict::Keep
            };
            outputs.push(Output {
                name: name.clone(),
                hash,
                paths,
                verdict,
                in_build,
            });
        }
    }
    outputs
}

/// The units of a profile directory in the layout of cargo 1.100, each as a
/// copy to judge. A unit is the folder `build/<package>/<hash>`, with its
/// fingerprint in `fingerprint/` and its outputs in `out/`. Its name is the
/// package with what the unit builds (`serde lib-serde`), read off the
/// fingerprint's file name, so that a library, its build script, the run of
/// that script and each test of one package are judged apart. A unit that
/// only checks (it leaves no library or program, as `cargo clippy` does) is
/// judged apart from the one that builds, as in the older layout.
fn unit_outputs(profile: &Path, unused_before: Option<SystemTime>) -> Vec<Output> {
    let mut groups: BTreeMap<(String, Kind), Copies> = BTreeMap::new();
    for (package, hash, unit) in units_in(profile) {
        let fingerprint = unit.join("fingerprint");
        let out = unit.join("out");
        let mut builds: Vec<String> = fs::read_dir(&fingerprint)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| {
                let path = file.path();
                (path.extension().is_some_and(|e| e == "json"))
                    .then(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))?
            })
            .collect();
        builds.sort();
        let script = builds
            .iter()
            .any(|b| b.starts_with("build-script-") || b.starts_with("run-build-script-"));
        let full = fs::read_dir(&out)
            .into_iter()
            .flatten()
            .flatten()
            .any(|file| {
                let name = file.file_name().to_string_lossy().into_owned();
                let is_dir = file.path().is_dir();
                // A file with no extension is a program; `.d` and `.rmeta` are
                // what a check leaves too.
                match name.rsplit_once('.') {
                    None => !is_dir,
                    Some((_, extension)) => {
                        is_full_output(&format!(".{extension}"), false)
                            && extension != "d"
                            && extension != "rmeta"
                    }
                }
            });
        let kind = if script {
            Kind::BuildScript
        } else if full {
            Kind::Full
        } else {
            Kind::Metadata
        };
        let name = format!("{package} {}", builds.join(","));
        let modified = newest_modification(&fingerprint).max(newest_modification(&out));
        groups
            .entry((name, kind))
            .or_default()
            .insert(hash, (modified, vec![unit]));
    }
    // No program at the top of the directory is told apart by these names,
    // so they count like the copies in `build`.
    judged(groups, unused_before, true)
}

/// The units of a profile directory in the layout of cargo 1.100: the
/// package's folder name, the unit's hash, and the unit's folder.
fn units_in(profile: &Path) -> Vec<(String, String, PathBuf)> {
    let mut units = Vec::new();
    for package in fs::read_dir(profile.join("build"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = package.file_name().to_string_lossy().into_owned();
        for unit in fs::read_dir(package.path()).into_iter().flatten().flatten() {
            let hash = unit.file_name().to_string_lossy().into_owned();
            let is_hash = hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit());
            if is_hash && unit.path().join("fingerprint").is_dir() {
                units.push((name.clone(), hash, unit.path()));
            }
        }
    }
    units.sort();
    units
}

/// What each unit was built against, read off its fingerprints.
#[derive(Debug, Default)]
struct Dependencies {
    /// The dependencies that each unit was built against.
    uses: HashMap<Unit, Vec<Dependency>>,
    /// The units that carry each fingerprint.
    carried_by: HashMap<u64, Vec<Unit>>,
    /// The package of each unit, from its fingerprint folder's name, written
    /// as a crate name (`_` for `-`).
    package: HashMap<Unit, String>,
    /// The units whose fingerprint cargo emptied: it is building them
    /// again, or their build failed or stopped.
    emptied: HashSet<Unit>,
    /// The libraries and build scripts, which other units can be built
    /// against. Tests and programs are not.
    dependable: HashSet<Unit>,
    /// The units whose folder holds no fingerprint yet: cargo made the
    /// folder for a build that has not finished the unit.
    unbuilt: HashSet<Unit>,
}

/// One dependency in a unit's fingerprint.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Dependency {
    /// Cargo's hash of the dependency's package and version.
    package: u64,
    /// The name that the unit knows it by: its crate name, the name that
    /// the unit renamed it to, or `build_script_build`.
    name: String,
    /// The fingerprint that the dependency carried when the unit was built.
    fingerprint: u64,
}

impl Dependencies {
    /// Read the fingerprints of every unit in `profiles`. A unit in one
    /// profile directory can depend on a unit in another: a build for
    /// another platform runs its build scripts and macros from the host's.
    /// Fails with the path of the first fingerprint that cannot be read.
    fn read(profiles: &[PathBuf]) -> std::result::Result<Self, PathBuf> {
        let mut read = Self::default();
        for (index, profile) in profiles.iter().enumerate() {
            // Each unit's package, hash and the folder of its fingerprints:
            // `.fingerprint/<package>-<hash>` up to cargo 1.99,
            // `build/<package>/<hash>/fingerprint` since 1.100.
            let mut folders: Vec<(String, String, PathBuf)> = Vec::new();
            let folder = profile.join(".fingerprint");
            match fs::read_dir(&folder) {
                Ok(entries) => {
                    for entry in entries.flatten() {
                        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                            continue;
                        }
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if let Some((package, hash, "")) = split_name(&name) {
                            folders.push((package.to_owned(), hash.to_owned(), entry.path()));
                        }
                    }
                }
                Err(_) if in_the_new_layout(profile) => {}
                Err(_) => return Err(folder),
            }
            for (package, hash, unit) in units_in(profile) {
                folders.push((package, hash, unit.join("fingerprint")));
            }
            for (package, hash, fingerprints_in) in folders {
                let unit = (index, hash);
                read.package.insert(unit.clone(), package.replace('-', "_"));
                let files = fs::read_dir(&fingerprints_in).map_err(|_| fingerprints_in.clone())?;
                let mut uses = Vec::new();
                let mut fingerprints = 0;
                for file in files.flatten() {
                    let path = file.path();
                    if path.extension().is_none_or(|e| e != "json") {
                        continue;
                    }
                    fingerprints += 1;
                    let (own, built_against) =
                        read_fingerprint(&path).ok_or_else(|| path.clone())?;
                    uses.extend(built_against);
                    if can_be_a_dependency(&path) {
                        read.dependable.insert(unit.clone());
                    }
                    match own {
                        Some(own) => read.carried_by.entry(own).or_default().push(unit.clone()),
                        None => {
                            read.emptied.insert(unit.clone());
                        }
                    }
                }
                if fingerprints == 0 {
                    read.unbuilt.insert(unit.clone());
                }
                read.uses.insert(unit, uses);
            }
        }
        Ok(read)
    }

    /// Every unit that has a fingerprint folder.
    fn units(&self) -> impl Iterator<Item = &Unit> {
        self.uses.keys()
    }

    /// Whether a fingerprint folder describes the unit. Cargo makes the
    /// folder before it writes any of the unit's outputs.
    fn describes(&self, unit: &Unit) -> bool {
        self.uses.contains_key(unit)
    }

    /// Whether the unit's fingerprint is complete, so that what it names
    /// is what its outputs were built against.
    fn finished(&self, unit: &Unit) -> bool {
        !self.emptied.contains(unit) && !self.unbuilt.contains(unit)
    }

    /// The `roots` and every unit that they were built against, directly or
    /// through others. `hosts` gives each profile's host, as
    /// `host_profiles` finds it.
    fn reached_from(
        &self,
        roots: impl IntoIterator<Item = Unit>,
        hosts: &[Option<usize>],
    ) -> HashSet<Unit> {
        let mut reached = HashSet::new();
        let mut todo: Vec<Unit> = roots.into_iter().collect();
        while let Some(unit) = todo.pop() {
            if reached.contains(&unit) {
                continue;
            }
            for dependency in self.uses.get(&unit).into_iter().flatten() {
                for used in self.carriers(dependency.fingerprint, unit.0, hosts) {
                    if !reached.contains(used) {
                        todo.push(used.clone());
                    }
                }
            }
            reached.insert(unit);
        }
        reached
    }

    /// The units that carry `fingerprint` and that a unit in profile `user`
    /// can be built against.
    fn carriers<'a>(
        &'a self,
        fingerprint: u64,
        user: usize,
        hosts: &'a [Option<usize>],
    ) -> impl Iterator<Item = &'a Unit> {
        let carriers = self.carried_by.get(&fingerprint).into_iter().flatten();
        carriers.filter(move |carrier| can_use(hosts, user, carrier.0))
    }

    /// The finished units that cargo would build again before any build
    /// used them, because a dependency that they were built against is
    /// gone: no unit that the prune keeps carries its fingerprint any more.
    /// A unit without outputs carries nothing, and neither does a unit
    /// that is gone itself, so the units built against it are gone next.
    ///
    /// A unit stays when cargo may be building the dependency, or failed
    /// to build it: a library or build script of the dependency's package
    /// has an emptied fingerprint and still has its outputs, or has no
    /// fingerprint yet in a profile directory that a build holds.
    fn built_against_gone(
        &self,
        hosts: &[Option<usize>],
        has_outputs: &dyn Fn(&Unit) -> bool,
        busy: &HashSet<usize>,
    ) -> HashSet<Unit> {
        // The packages that each package hash names, learned from the
        // dependencies that some unit still carries. A unit that renamed a
        // dependency names it by the new name, which no folder carries.
        let mut packages: HashMap<u64, HashSet<&str>> = HashMap::new();
        for dependency in self.uses.values().flatten() {
            for carrier in self
                .carried_by
                .get(&dependency.fingerprint)
                .into_iter()
                .flatten()
            {
                if let Some(package) = self.package.get(carrier) {
                    packages
                        .entry(dependency.package)
                        .or_default()
                        .insert(package);
                }
            }
        }
        let in_flux: HashSet<&str> = self
            .emptied
            .iter()
            .filter(|unit| self.dependable.contains(*unit) && has_outputs(unit))
            .chain(self.unbuilt.iter().filter(|unit| busy.contains(&unit.0)))
            .filter_map(|unit| self.package.get(unit).map(String::as_str))
            .collect();
        let may_be_in_flux = |unit: &Unit, dependency: &Dependency| {
            let own = (dependency.name == "build_script_build")
                .then(|| self.package.get(unit).map(String::as_str))
                .flatten();
            let learned = packages.get(&dependency.package).into_iter().flatten();
            learned
                .copied()
                .chain(own)
                .chain([dependency.name.as_str()])
                .any(|package| in_flux.contains(package))
        };
        let mut gone: HashSet<Unit> = HashSet::new();
        loop {
            let newly: Vec<Unit> = self
                .uses
                .iter()
                .filter(|(unit, _)| self.finished(unit) && !gone.contains(*unit))
                .filter(|(unit, dependencies)| {
                    dependencies.iter().any(|dependency| {
                        let carried = self
                            .carriers(dependency.fingerprint, unit.0, hosts)
                            .any(|carrier| !gone.contains(carrier) && has_outputs(carrier));
                        !carried && !may_be_in_flux(unit, dependency)
                    })
                })
                .map(|(unit, _)| unit.clone())
                .collect();
            if newly.is_empty() {
                return gone;
            }
            gone.extend(newly);
        }
    }
}

/// Whether the fingerprint at `json` belongs to a unit that others can be
/// built against: a library (`lib-…`), a build script (`build-script-…`)
/// or the run of one (`run-build-script-…`). Tests and programs are not.
fn can_be_a_dependency(json: &Path) -> bool {
    let name = json.file_name().unwrap_or_default().to_string_lossy();
    ["lib-", "build-", "run-"]
        .iter()
        .any(|kind| name.starts_with(kind))
}

/// A fingerprint's own hash, and the dependencies that it was built
/// against; `None` when either cannot be read. Cargo writes the own hash
/// into the file beside the JSON, as the hexadecimal of its little-endian
/// bytes. It empties that file when it decides to build the unit again,
/// and fills it when the build ends. So a unit whose build is running,
/// failed or stopped has no own hash, and no other unit can depend on it
/// as it is. The JSON's `deps` lists each dependency as `[package, name,
/// public, fingerprint]`.
fn read_fingerprint(json: &Path) -> Option<(Option<u64>, Vec<Dependency>)> {
    let text = fs::read_to_string(json.with_extension("")).ok()?;
    let text = text.trim();
    let own = if text.is_empty() {
        None
    } else if text.len() == 16 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
        // The text gives the lowest byte first, so the parsed number has
        // its bytes in reverse order.
        Some(u64::from_str_radix(text, 16).ok()?.swap_bytes())
    } else {
        return None;
    };
    let fingerprint: serde_json::Value = serde_json::from_slice(&fs::read(json).ok()?).ok()?;
    let built_against = fingerprint
        .get("deps")?
        .as_array()?
        .iter()
        .map(|dep| {
            Some(Dependency {
                package: dep.get(0)?.as_u64()?,
                name: dep.get(1)?.as_str()?.to_owned(),
                fingerprint: dep.get(3)?.as_u64()?,
            })
        })
        .collect::<Option<Vec<Dependency>>>()?;
    Some((own, built_against))
}

/// When the latest build of each unit in a profile directory began, read
/// off `invoked.timestamp` in the unit's fingerprint folder. Only units
/// whose latest build finished are listed. Cargo empties a unit's
/// fingerprint (the file `lib-foo` beside `lib-foo.json`) when it decides
/// to build the unit again, and writes it when the build ends. So an empty
/// fingerprint, or one written before the build began, belongs to a unit
/// that is being built now, or that failed to build.
fn finished_builds(profile: &Path) -> HashMap<String, SystemTime> {
    let mut started: HashMap<String, SystemTime> = HashMap::new();
    let mut unfinished: HashSet<String> = HashSet::new();
    let folders = fs::read_dir(profile.join(".fingerprint"));
    for entry in folders.into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((_, hash, "")) = split_name(&name) else {
            continue;
        };
        let folder = entry.path();
        let Some(start) = modified(&folder.join("invoked.timestamp")) else {
            continue;
        };
        let mut fingerprints = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .map(|json| fs::metadata(json.with_extension("")).ok())
            .peekable();
        let written_after_start = |own: Option<fs::Metadata>| {
            own.is_some_and(|m| m.len() > 0 && m.modified().is_ok_and(|t| t >= start))
        };
        if fingerprints.peek().is_some() && fingerprints.all(written_after_start) {
            let latest = started.entry(hash.to_owned()).or_insert(start);
            *latest = (*latest).max(start);
        } else {
            unfinished.insert(hash.to_owned());
        }
    }
    started.retain(|hash, _| !unfinished.contains(hash));
    started
}

/// Why the prune deletes an object file of a unit that it keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeftOver {
    /// An earlier build of the unit wrote it, and the latest build did not
    /// reuse it.
    EarlierBuild,
    /// The unit is a library, and its rlib holds the same code.
    InRlib,
}

/// The object files in `dir` that nothing reads, for the units in `started`
/// (when each one's latest build began, for the builds that finished).
///
/// A library's programs read its code from its rlib, so every loose object
/// file of a library goes. A unit that also makes a program or a shared
/// library keeps them, because that output names them by path.
///
/// A program keeps the object files of its latest build. Each build gives
/// all of a unit's object files one mark, and the files that it wrote after
/// it began carry that mark. Files that it reused carry it too, though they
/// keep their old times, so a file with another mark is left over. A build
/// can also reuse every file and write none, as when only a crate that it
/// depends on changed. Then its mark cannot be told, but the system noted
/// on each file that it linked the time of the link. A file that nothing
/// has written or linked since the build began is left over in either case.
fn left_over_objects(
    dir: &Path,
    started: &HashMap<String, SystemTime>,
) -> HashMap<PathBuf, LeftOver> {
    struct Object {
        path: PathBuf,
        mark: String,
        written_since_start: bool,
        changed_since_start: bool,
    }
    let mut units: HashMap<String, Vec<Object>> = HashMap::new();
    let mut rlibs: HashSet<String> = HashSet::new();
    let mut linked: HashSet<String> = HashSet::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let Some((_, hash, rest)) = split_name(&file_name) else {
            continue;
        };
        let Some(mark) = object_mark(rest) else {
            if rest == ".rlib" {
                rlibs.insert(hash.to_owned());
            } else if names_its_objects(rest) {
                linked.insert(hash.to_owned());
            }
            continue;
        };
        let Some(start) = started.get(hash) else {
            continue;
        };
        let Ok(meta) = fs::metadata(entry.path()) else {
            continue;
        };
        let Ok(written) = meta.modified() else {
            continue;
        };
        units.entry(hash.to_owned()).or_default().push(Object {
            path: entry.path(),
            mark: mark.to_owned(),
            written_since_start: written >= *start,
            changed_since_start: changed(&meta) >= *start,
        });
    }
    let mut left_over = HashMap::new();
    for (hash, objects) in units {
        if rlibs.contains(&hash) && !linked.contains(&hash) {
            left_over.extend(objects.into_iter().map(|o| (o.path, LeftOver::InRlib)));
            continue;
        }
        let latest: HashSet<&str> = objects
            .iter()
            .filter(|o| o.written_since_start)
            .map(|o| o.mark.as_str())
            .collect();
        let left_over_earlier = |o: &&Object| {
            !o.changed_since_start || (!latest.is_empty() && !latest.contains(o.mark.as_str()))
        };
        let earlier = objects.iter().filter(left_over_earlier);
        left_over.extend(earlier.map(|o| (o.path.clone(), LeftOver::EarlierBuild)));
    }
    left_over
}

/// Whether an output of a unit records the unit's object files by their
/// paths: a program (no extension) or a shared library. A backtrace through
/// such an output reads the loose object files.
fn names_its_objects(rest: &str) -> bool {
    rest.is_empty() || rest == ".dylib" || rest == ".so"
}

/// The programs that cargo copied to the top of a profile directory, with
/// the time that each was last written: files that a person can run, whose
/// names carry no hash and no extension. A build writes the program there
/// each time that it links it again.
fn top_programs(profile: &Path) -> Vec<(PathBuf, SystemTime)> {
    let entries = fs::read_dir(profile).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            // On Windows a program's name ends in `.exe`.
            let name = name
                .strip_suffix(std::env::consts::EXE_SUFFIX)
                .unwrap_or(&name);
            if name.starts_with('.') || name.contains('.') || split_name(name).is_some() {
                return None;
            }
            let meta = fs::symlink_metadata(entry.path()).ok()?;
            let runnable = crate::file_metadata::runnable(&entry.path(), &meta);
            let modified = meta.modified().ok()?;
            runnable.then(|| (entry.path(), modified))
        })
        .collect()
}

/// The mark that one build gives all of a unit's object files: the last
/// part of the name before `.rcgu.o`. In
/// `font-0123456789abcdef.0kz2xw1q0ru8e5qvlz7cq0ptp.0qtbb7q.rcgu.o` it is
/// `0qtbb7q`. Without incremental builds, rustc names the files by number
/// (`.font.89abcdef01234567-cgu.3.rcgu.o`), and every build writes each of
/// them again, so a number that the latest build did not write is left
/// over from an earlier build with more files.
fn object_mark(rest: &str) -> Option<&str> {
    let mark = rest.strip_suffix(".rcgu.o")?.rsplit('.').next()?;
    (!mark.is_empty()).then_some(mark)
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Whether a copy is a full build (a library, a program, object code) or
/// only the metadata that `cargo check` and clippy write. The prune keeps the
/// two apart: a gate that checks and then tests uses both, made at different
/// times.
///
/// A crate's build script and each run of it are folders in `build/` with
/// the crate's name, and the prune keeps them apart too. Cargo links the
/// script again in each build that plans it, and that makes the script's
/// folder newer than the run's folder. In one group, a run that cargo could
/// still use would go as an older copy of the script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Full,
    Metadata,
    BuildScript,
}

fn is_full_output(rest: &str, is_dir: bool) -> bool {
    if is_dir {
        return true;
    }
    rest.is_empty()
        || [".rlib", ".dylib", ".so", ".a", ".o", ".dll", ".exe"]
            .iter()
            .any(|ext| rest.ends_with(ext))
}

/// `libfoo-0123456789abcdef.rlib` → (`libfoo`, `0123456789abcdef`, `.rlib`).
fn split_name(file_name: &str) -> Option<(&str, &str, &str)> {
    let dash = file_name
        .char_indices()
        .filter(|(_, c)| *c == '-')
        .find_map(|(i, _)| {
            let hash = file_name.get(i + 1..i + 17)?;
            let after = file_name.get(i + 17..)?;
            (hash.chars().all(|c| c.is_ascii_hexdigit())
                && (after.is_empty() || after.starts_with('.')))
            .then_some(i)
        })?;
    Some((
        &file_name[..dash],
        &file_name[dash + 1..dash + 17],
        &file_name[dash + 17..],
    ))
}

/// The crate or test that a file belongs to. Libraries carry a `lib` prefix
/// that their dependency-info file does not.
fn unit_name(name: &str, rest: &str) -> String {
    let is_library = [".rlib", ".rmeta", ".dylib", ".so", ".a"].contains(&rest);
    match name.strip_prefix("lib") {
        Some(bare) if is_library => bare.to_owned(),
        _ => name.to_owned(),
    }
}

fn newest_modification(path: &Path) -> SystemTime {
    let own = fs::metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
    if !path.is_dir() {
        return own;
    }
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().and_then(|m| m.modified()).ok())
        .fold(own, SystemTime::max)
}

/// Bytes on disk under `path`, as `du` counts them: a file with several
/// names there counts once, and symbolic links inside are not followed.
/// `path` itself may be a link: a checkout's `target` links to its real
/// build folder (`build_folder`), and the prune reported its 38 GB as
/// 0 KB until it followed that one link (2026-11-21).
pub fn size_of(path: &Path) -> u64 {
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    fn walk(path: &Path, seen: &mut HashSet<(u64, u64)>) -> u64 {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return 0;
        };
        if !meta.is_dir() {
            let counted_before = other_names(&meta).is_some_and(|(key, _)| !seen.insert(key));
            return if counted_before { 0 } else { disk_bytes(&meta) };
        }
        let inside: u64 = fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| walk(&e.path(), seen))
            .sum();
        disk_bytes(&meta) + inside
    }
    walk(path, &mut HashSet::new())
}

pub fn human(bytes: u64) -> String {
    let gb = bytes as f64 / 1_073_741_824.0;
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else if bytes >= 1_048_576 {
        format!("{:.0} MB", bytes as f64 / 1_048_576.0)
    } else {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    }
}

// Why not the CLI or the UI: no command or window runs xtask. The naming rules
// decide what the prune deletes, and a test on the real target folder would
// delete the outputs of live builds.
#[cfg(test)]
mod tests {
    use super::*;

    /// Set the time of a file or a folder. Windows sets a time only through
    /// a handle opened to write, and opens a folder only with
    /// FILE_FLAG_BACKUP_SEMANTICS; a handle opened to read was refused
    /// ("Access is denied", 2026-11-17).
    fn set_time(path: &std::path::Path, at: std::time::SystemTime) -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.write(true).custom_flags(0x0200_0000);
        }
        #[cfg(not(windows))]
        options.read(true);
        options.open(path)?.set_modified(at)
    }

    /// Prune as `cargo xtask prune` does: leave alone the profile
    /// directories that a build holds.
    fn prune(target: &Path) -> Result<Pruned> {
        prune_unused(target, None, false)
    }

    #[test]
    fn names_split_into_unit_hash_and_extension() {
        assert_eq!(
            split_name("libserde-0123456789abcdef.rlib"),
            Some(("libserde", "0123456789abcdef", ".rlib"))
        );
        assert_eq!(
            split_name("add_style-1cde09073571435b"),
            Some(("add_style", "1cde09073571435b", ""))
        );
        assert_eq!(
            split_name("add_style-1cde09073571435b.add_style.e88bc3db997f9f01-cgu.0.rcgu.o"),
            Some((
                "add_style",
                "1cde09073571435b",
                ".add_style.e88bc3db997f9f01-cgu.0.rcgu.o"
            ))
        );
        assert_eq!(
            split_name("loveletter-ui-macos-0123456789abcdef"),
            Some(("loveletter-ui-macos", "0123456789abcdef", ""))
        );
        assert_eq!(split_name("loveletter"), None);
        assert_eq!(split_name("loveletter.d"), None);
    }

    #[test]
    fn libraries_and_their_dependency_info_share_a_name() {
        assert_eq!(unit_name("libserde", ".rlib"), "serde");
        assert_eq!(unit_name("serde", ".d"), "serde");
        assert_eq!(unit_name("liblibm", ".rmeta"), "libm");
        assert_eq!(unit_name("libm", ".d"), "libm");
    }

    #[test]
    fn older_copies_go_and_the_newest_stays() {
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let deps = profile.join("deps");
        fs::create_dir_all(&deps).unwrap_or_else(|e| panic!("{e}"));
        // Cargo makes a fingerprint folder for every copy that it builds.
        for folder in [
            "serde-1111111111111111",
            "serde-2222222222222222",
            "serde-3333333333333333",
        ] {
            fs::create_dir_all(profile.join(".fingerprint").join(folder))
                .unwrap_or_else(|e| panic!("{e}"));
        }
        fs::create_dir_all(profile.join("incremental/x")).unwrap_or_else(|e| panic!("{e}"));
        let old = SystemTime::now() - Duration::from_secs(5 * 60 * 60);
        for (file, when) in [
            ("libserde-1111111111111111.rlib", Some(old)),
            ("serde-1111111111111111.d", Some(old)),
            ("libserde-2222222222222222.rlib", None),
            ("serde-2222222222222222.d", None),
            ("libserde-3333333333333333.rmeta", Some(old)),
        ] {
            let path = deps.join(file);
            let f = File::create(&path).unwrap_or_else(|e| panic!("{e}"));
            if let Some(when) = when {
                f.set_modified(when).unwrap_or_else(|e| panic!("{e}"));
            }
        }
        let pruned = prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        let mut left: Vec<String> = fs::read_dir(&deps)
            .unwrap_or_else(|e| panic!("{e}"))
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        // The check-only copy is the only one of its kind, so it stays.
        assert_eq!(
            left,
            [
                "libserde-2222222222222222.rlib",
                "libserde-3333333333333333.rmeta",
                "serde-2222222222222222.d"
            ]
        );
        assert!(!profile.join("incremental").exists());
        assert!(!profile.join(".fingerprint/serde-1111111111111111").exists());
        assert!(pruned.busy_profiles.is_empty());
    }

    #[test]
    fn what_an_older_cargo_left_goes_from_a_folder_of_the_new_layout() {
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let dir = |path: &str| {
            fs::create_dir_all(profile.join(path)).unwrap_or_else(|e| panic!("{e}"));
        };
        // Cargo 1.100: two copies of one unit, each in a folder of its own.
        for unit in ["1111111111111111", "2222222222222222"] {
            dir(&format!("build/serde/{unit}/fingerprint"));
            dir(&format!("build/serde/{unit}/out"));
            File::create(profile.join(format!("build/serde/{unit}/out/libserde-{unit}.rlib")))
                .unwrap_or_else(|e| panic!("{e}"));
        }
        // What cargo 1.99 left: outputs, fingerprints, a build script.
        dir("deps");
        dir(".fingerprint/serde-3333333333333333");
        dir("build/serde-4444444444444444/out");
        dir("incremental/x");
        File::create(profile.join("deps/libserde-3333333333333333.rlib"))
            .unwrap_or_else(|e| panic!("{e}"));
        // A program at the top, older than two weeks.
        let program = File::create(profile.join("loveletter")).unwrap_or_else(|e| panic!("{e}"));
        program
            .set_modified(SystemTime::now() - Duration::from_secs(40 * 24 * 60 * 60))
            .unwrap_or_else(|e| panic!("{e}"));
        drop(program);

        let pruned = prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        for gone in [
            "deps",
            ".fingerprint",
            "build/serde-4444444444444444",
            "incremental",
        ] {
            assert!(!profile.join(gone).exists(), "{gone} stayed");
        }
        // Both units stay: they were made in one sitting.
        for unit in ["1111111111111111", "2222222222222222"] {
            assert!(
                profile
                    .join(format!("build/serde/{unit}/out/libserde-{unit}.rlib"))
                    .is_file(),
                "{unit} went"
            );
        }
        assert!(pruned.old_layout_entries >= 3, "{pruned:?}");
        assert!(pruned.old_programs.is_empty(), "{pruned:?}");
        assert!(profile.join("loveletter").is_file());

        // A second prune finds the profile directory again, without the
        // `.fingerprint` folder, and has nothing to delete.
        dir("incremental/x");
        let again = prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        assert!(!profile.join("incremental").exists());
        assert_eq!(again.old_layout_entries, 0);
    }

    #[test]
    fn a_build_unused_for_weeks_goes_when_room_is_short() {
        // The VM's case: its plain debug build of the app was a month older
        // than the last build of xtask in the same profile.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let deps = profile.join("deps");
        fs::create_dir_all(&deps).unwrap_or_else(|e| panic!("{e}"));
        let month_ago = SystemTime::now() - Duration::from_secs(30 * 24 * 60 * 60);
        let touch = |path: &Path, when: Option<SystemTime>| {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
            }
            let f = File::create(path).unwrap_or_else(|e| panic!("{e}"));
            if let Some(when) = when {
                f.set_modified(when).unwrap_or_else(|e| panic!("{e}"));
            }
        };
        for (path, when) in [
            ("deps/xtask-1111111111111111", None),
            ("deps/libclap-2222222222222222.rlib", None),
            ("deps/loveletter_macos-3333333333333333", Some(month_ago)),
            ("deps/libobjc2-4444444444444444.rlib", Some(month_ago)),
            ("loveletter-macos", Some(month_ago)),
            ("xtask", None),
            (".cargo-lock", Some(month_ago)),
            (".fingerprint/xtask-1111111111111111/bin-xtask", None),
            (".fingerprint/clap-2222222222222222/lib-clap", None),
            (
                ".fingerprint/loveletter-ui-macos-3333333333333333/bin-loveletter-macos",
                Some(month_ago),
            ),
            (
                ".fingerprint/objc2-4444444444444444/lib-objc2",
                Some(month_ago),
            ),
        ] {
            touch(&profile.join(path), when);
        }
        // Cargo copies the programs to the top, where a person can run them.
        for program in ["loveletter-macos", "xtask"] {
            crate::file_metadata::set_runnable(&profile.join(program), true)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        let left = |dir: &Path| -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(dir)
                .unwrap_or_else(|e| panic!("{e}"))
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        // An ordinary prune keeps the newest copy of every name, however old.
        prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(left(&deps).len(), 4);
        let before = unused_before(target.path())
            .unwrap_or_else(|| panic!("the fingerprints date the newest build"));
        prune_unused(target.path(), Some(before), false).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            left(&deps),
            ["libclap-2222222222222222.rlib", "xtask-1111111111111111"]
        );
        // The app's program at the top goes with its last build. The prune
        // made the lock files that cargo would make.
        assert_eq!(
            left(&profile),
            [
                ".cargo-artifact-lock",
                ".cargo-build-lock",
                ".cargo-lock",
                ".fingerprint",
                "deps",
                "xtask"
            ]
        );
        assert_eq!(
            left(&profile.join(".fingerprint")),
            ["clap-2222222222222222", "xtask-1111111111111111"]
        );
    }

    #[test]
    fn the_instrumented_build_is_a_profile_directory_too() {
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        for profile in ["debug", "instrumented/debug", "instrumented/profiles/ui-x"] {
            let dir = target.path().join(profile);
            let marker = if profile.contains("profiles") {
                "x"
            } else {
                ".fingerprint"
            };
            fs::create_dir_all(dir.join(marker)).unwrap_or_else(|e| panic!("{e}"));
        }
        assert_eq!(
            profile_dirs(target.path()),
            [
                target.path().join("debug"),
                target.path().join("instrumented/debug")
            ]
        );
    }

    /// Write a file with these contents, its modification time set when one
    /// is given.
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

    /// Write the fingerprint that cargo leaves for a unit in `folder`: its
    /// own hash in the file `lib-x`, and the fingerprints that it was built
    /// against in `lib-x.json`.
    fn fingerprint(
        profile: &Path,
        folder: &str,
        own: u64,
        built_against: &[u64],
        when: Option<SystemTime>,
    ) {
        let built_against: Vec<(u64, &str, u64)> =
            built_against.iter().map(|f| (1, "x", *f)).collect();
        fingerprint_of(profile, folder, "lib-x", Some(own), &built_against, when);
    }

    /// Write the fingerprint that cargo leaves for a unit in `folder`: its
    /// own hash in the file `kind` (empty when cargo emptied it), and in
    /// `kind.json` the dependencies that it was built against, each as
    /// (package, name, fingerprint).
    fn fingerprint_of(
        profile: &Path,
        folder: &str,
        kind: &str,
        own: Option<u64>,
        built_against: &[(u64, &str, u64)],
        when: Option<SystemTime>,
    ) {
        let dir = profile.join(".fingerprint").join(folder);
        let hex: String = own
            .map(u64::to_le_bytes)
            .iter()
            .flatten()
            .map(|b| format!("{b:02x}"))
            .collect();
        write_at(&dir.join(kind), &hex, when);
        let deps: Vec<serde_json::Value> = built_against
            .iter()
            .map(|(package, name, f)| serde_json::json!([package, name, false, f]))
            .collect();
        let json = serde_json::json!({ "rustc": 1, "deps": deps }).to_string();
        write_at(&dir.join(format!("{kind}.json")), &json, when);
    }

    /// The names in a directory, sorted.
    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("{e}"))
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn fingerprints_are_read_as_cargo_writes_them() {
        // Copied from this Mac's target/release on 2026-11-07: serde's run
        // of its build script lists the compiled build script, and the
        // compiled build script's own file holds this hexadecimal.
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let json = dir.path().join("run-build-script-build-script-build.json");
        write_at(
            &json,
            r#"{"rustc":13976775244188850736,"deps":[[6557439603276904804,"build_script_build",false,12566602752354065343]],"local":[]}"#,
            None,
        );
        write_at(&json.with_extension(""), "bf9b825f9f8a65ae", None);
        let script = Dependency {
            package: 6557439603276904804,
            name: "build_script_build".to_owned(),
            fingerprint: 12566602752354065343,
        };
        assert_eq!(
            read_fingerprint(&json),
            Some((Some(12566602752354065343), vec![script.clone()]))
        );
        // A build that failed or stopped leaves the own hash empty.
        write_at(&json.with_extension(""), "", None);
        assert_eq!(read_fingerprint(&json), Some((None, vec![script])));
        write_at(&json, r#"{"rustc":1,"deps":[[1,"x",false]]}"#, None);
        assert_eq!(read_fingerprint(&json), None);
    }

    #[test]
    fn a_dependency_that_every_build_reuses_stays_when_room_is_short() {
        // The VM's case on 2026-11-07: clap and its derive macro were built
        // a month before, and every build of xtask since reused them.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let deps = profile.join("deps");
        let month_ago = Some(SystemTime::now() - Duration::from_secs(30 * 24 * 60 * 60));
        for (file, when) in [
            ("xtask-1111111111111111", None),
            ("libclap-2222222222222222.rlib", month_ago),
            ("libclap_derive-5555555555555555.dylib", month_ago),
            ("loveletter_macos-3333333333333333", month_ago),
            ("libobjc2-4444444444444444.rlib", month_ago),
        ] {
            write_at(&deps.join(file), "", when);
        }
        fingerprint(&profile, "xtask-1111111111111111", 1, &[2], None);
        fingerprint(&profile, "clap-2222222222222222", 2, &[5], month_ago);
        fingerprint(&profile, "clap_derive-5555555555555555", 5, &[], month_ago);
        fingerprint(
            &profile,
            "loveletter-ui-macos-3333333333333333",
            3,
            &[4],
            month_ago,
        );
        fingerprint(&profile, "objc2-4444444444444444", 4, &[], month_ago);
        let before = unused_before(target.path())
            .unwrap_or_else(|| panic!("the fingerprints date the newest build"));
        let dry = prune_unused(target.path(), Some(before), true).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(names_in(&deps).len(), 5, "a dry run deletes nothing");
        let done =
            prune_unused(target.path(), Some(before), false).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            names_in(&deps),
            [
                "libclap-2222222222222222.rlib",
                "libclap_derive-5555555555555555.dylib",
                "xtask-1111111111111111"
            ]
        );
        assert_eq!(
            names_in(&profile.join(".fingerprint")),
            [
                "clap-2222222222222222",
                "clap_derive-5555555555555555",
                "xtask-1111111111111111"
            ]
        );
        assert_eq!(done.kept_entries, 2);
        assert_eq!(done.unreadable, None);
        assert_eq!(
            (dry.removed_entries, dry.kept_entries),
            (done.removed_entries, done.kept_entries)
        );
    }

    #[test]
    fn an_older_copy_that_a_kept_build_depends_on_stays() {
        // Two builds made hours apart use two copies of serde (one with a
        // feature, one without). The older copy is still in use, even
        // though a newer one of the same name exists. A build for another
        // platform runs its macros from the host's profile directory.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let host = target.path().join("debug");
        let other = target.path().join("x86_64-unknown-linux-gnu/debug");
        let hours_ago = Some(SystemTime::now() - Duration::from_secs(5 * 60 * 60));
        for (file, when) in [
            ("libserde-1111111111111111.rlib", hours_ago),
            ("libserde-2222222222222222.rlib", None),
            ("libserde-4444444444444444.rlib", hours_ago),
            ("xtask-3333333333333333", hours_ago),
            ("libserde_derive-6666666666666666.dylib", hours_ago),
            ("libserde_derive-7777777777777777.dylib", None),
        ] {
            write_at(&host.join("deps").join(file), "", when);
        }
        write_at(&other.join("deps/cli-8888888888888888"), "", None);
        fingerprint(&host, "serde-1111111111111111", 11, &[], hours_ago);
        fingerprint(&host, "serde-2222222222222222", 22, &[], None);
        fingerprint(&host, "serde-4444444444444444", 44, &[], hours_ago);
        fingerprint(&host, "xtask-3333333333333333", 33, &[11], hours_ago);
        fingerprint(&host, "serde_derive-6666666666666666", 66, &[], hours_ago);
        fingerprint(&host, "serde_derive-7777777777777777", 77, &[], None);
        fingerprint(&other, "loveletter-cli-8888888888888888", 88, &[66], None);
        let pruned = prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            names_in(&host.join("deps")),
            [
                "libserde-1111111111111111.rlib",
                "libserde-2222222222222222.rlib",
                "libserde_derive-6666666666666666.dylib",
                "libserde_derive-7777777777777777.dylib",
                "xtask-3333333333333333"
            ]
        );
        assert_eq!(pruned.kept_entries, 2);
    }

    /// Write one unit of the layout of cargo 1.100 in `profile`, at
    /// `<package>/<hash>`: its fingerprint (`kind`, with its own hash and
    /// what it was built against) and one output file.
    fn unit(
        profile: &Path,
        at: &str,
        kind: &str,
        output: &str,
        own: u64,
        built_against: &[u64],
        when: Option<SystemTime>,
    ) {
        let unit = profile.join("build").join(at);
        let fingerprints = unit.join("fingerprint");
        let hex: String = own
            .to_le_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        write_at(&fingerprints.join(kind), &hex, when);
        let deps: Vec<serde_json::Value> = built_against
            .iter()
            .map(|f| serde_json::json!([1, "x", false, f]))
            .collect();
        let json = serde_json::json!({ "rustc": 1, "deps": deps }).to_string();
        write_at(&fingerprints.join(format!("{kind}.json")), &json, when);
        write_at(&unit.join("out").join(output), "", when);
        if let Some(when) = when {
            // The folders carry the time of their newest file, as on disk.
            for folder in [fingerprints, unit.join("out")] {
                set_time(&folder, when).unwrap_or_else(|e| panic!("{e}"));
            }
        }
    }

    #[test]
    fn in_the_new_layout_an_older_unit_goes_unless_a_kept_one_was_built_against_it() {
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let hours_ago = Some(SystemTime::now() - Duration::from_secs(5 * 60 * 60));
        let lib = "lib-serde";
        // Three copies of serde's library: two of hours ago and one of now.
        unit(
            &profile,
            "serde/1111111111111111",
            lib,
            "libserde-1.rlib",
            11,
            &[],
            hours_ago,
        );
        unit(
            &profile,
            "serde/2222222222222222",
            lib,
            "libserde-2.rlib",
            22,
            &[],
            None,
        );
        unit(
            &profile,
            "serde/4444444444444444",
            lib,
            "libserde-4.rlib",
            44,
            &[],
            hours_ago,
        );
        // A program of hours ago, the only copy of its name, was built
        // against the first copy.
        unit(
            &profile,
            "xtask/3333333333333333",
            "bin-xtask",
            "xtask-3",
            33,
            &[11],
            hours_ago,
        );
        // serde's build script and a check of serde are units of the same
        // package and of hours ago. Neither is an older copy of the library.
        unit(
            &profile,
            "serde/5555555555555555",
            "build-script-build-script-build",
            "build_script_build-5",
            55,
            &[],
            hours_ago,
        );
        unit(
            &profile,
            "serde/6666666666666666",
            lib,
            "libserde-6.rmeta",
            66,
            &[],
            hours_ago,
        );

        let pruned = prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            names_in(&profile.join("build/serde")),
            [
                "1111111111111111",
                "2222222222222222",
                "5555555555555555",
                "6666666666666666"
            ],
            "the copy that no kept unit was built against stays, or a needed one went"
        );
        assert_eq!(names_in(&profile.join("build/xtask")), ["3333333333333333"]);
        // The older copy that the program needs is counted as kept.
        assert_eq!(pruned.kept_entries, 1, "{pruned:?}");
        // A second prune finds nothing more to delete.
        let again = prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(again.removed_entries, 0, "{again:?}");
    }

    #[test]
    fn an_unreadable_fingerprint_keeps_every_unused_build() {
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let deps = profile.join("deps");
        let month_ago = Some(SystemTime::now() - Duration::from_secs(30 * 24 * 60 * 60));
        for (file, when) in [
            ("xtask-1111111111111111", None),
            ("libserde-2222222222222222.rlib", None),
            ("libserde-3333333333333333.rlib", month_ago),
            ("libobjc2-4444444444444444.rlib", month_ago),
        ] {
            write_at(&deps.join(file), "", when);
        }
        fingerprint(&profile, "xtask-1111111111111111", 1, &[2], None);
        write_at(
            &profile.join(".fingerprint/xtask-1111111111111111/lib-x.json"),
            "{",
            None,
        );
        fingerprint(&profile, "objc2-4444444444444444", 4, &[], month_ago);
        let before = unused_before(target.path())
            .unwrap_or_else(|| panic!("the fingerprints date the newest build"));
        let pruned =
            prune_unused(target.path(), Some(before), false).unwrap_or_else(|e| panic!("{e}"));
        // The older copy of serde goes by name alone; objc2 stays.
        assert_eq!(
            names_in(&deps),
            [
                "libobjc2-4444444444444444.rlib",
                "libserde-2222222222222222.rlib",
                "xtask-1111111111111111"
            ]
        );
        assert_eq!(
            pruned.unreadable,
            Some(profile.join(".fingerprint/xtask-1111111111111111/lib-x.json"))
        );
    }

    #[test]
    fn object_marks_are_read_from_the_name() {
        // Names as rustc 1.99 writes them on this Mac: with incremental
        // builds (the workspace's crates), and without (crates.io's).
        fn mark(name: &str) -> Option<&str> {
            split_name(name).and_then(|(_, _, rest)| object_mark(rest))
        }
        assert_eq!(
            mark("loveletter_font-8346464887cdda25.022fdgu7m6jhtmdpwmd0072pf.0qtbb7q.rcgu.o"),
            Some("0qtbb7q")
        );
        assert_eq!(
            mark("tempfile-1d040234034f0d45.tempfile.39750fd00b1fbd08-cgu.1.rcgu.o"),
            Some("1")
        );
        assert_eq!(mark("libloveletter_font-8346464887cdda25.rlib"), None);
        assert_eq!(mark("loveletter_font-8346464887cdda25.d"), None);
    }

    /// Write `bytes` bytes to a file, its modification time set.
    fn write_sized(path: &Path, bytes: usize, when: SystemTime) {
        write_at(path, &"x".repeat(bytes), Some(when));
    }

    fn hard_link(from: &Path, to: &Path) {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
        }
        fs::hard_link(from, to).unwrap_or_else(|e| panic!("{e}"));
    }

    /// Mark in the unit's fingerprint folder when its latest build began.
    fn invoked(profile: &Path, folder: &str, when: SystemTime) {
        let path = profile
            .join(".fingerprint")
            .join(folder)
            .join("invoked.timestamp");
        write_at(&path, "", Some(when));
    }

    #[test]
    fn object_files_of_earlier_builds_go_and_the_latest_build_keeps_its_own() {
        // A test program built again: its latest build wrote the object file
        // that changed and linked the other from its incremental cache under
        // the new mark, where it keeps the time of the build that first
        // wrote it. The program records both by path, so both stay.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let deps = profile.join("deps");
        let now = SystemTime::now();
        let minutes = |m: u64| Duration::from_secs(m * 60);
        let began = now - minutes(120);
        let earlier = now - minutes(300);
        let font = "font-0123456789abcdef";
        write_at(&deps.join(font), "", Some(began + minutes(2)));
        write_at(
            &deps.join("font-0123456789abcdef.d"),
            "",
            Some(began + minutes(1)),
        );
        let changed_before = deps.join(format!("{font}.aaaa.0old000.rcgu.o"));
        let reused_before = deps.join(format!("{font}.bbbb.0old000.rcgu.o"));
        let changed_now = deps.join(format!("{font}.aaaa.1new111.rcgu.o"));
        let reused_now = deps.join(format!("{font}.bbbb.1new111.rcgu.o"));
        write_sized(&changed_before, 20_000, earlier);
        write_sized(&reused_before, 30_000, earlier);
        hard_link(&reused_before, &reused_now);
        write_sized(&changed_now, 20_000, began + minutes(1));
        // rustc's incremental cache links the latest build's files too.
        hard_link(&changed_now, &profile.join("incremental/font-x/s-1/aaaa.o"));
        hard_link(&reused_now, &profile.join("incremental/font-x/s-1/bbbb.o"));
        invoked(&profile, "font-0123456789abcdef", began);
        fingerprint(
            &profile,
            "font-0123456789abcdef",
            1,
            &[],
            Some(began + minutes(2)),
        );
        // A program built without incremental builds, as in release: its
        // latest build made two object files, and an earlier one made three.
        let app = "app-1111111111111111.app.89abcdef01234567-cgu";
        for (index, when) in [(0, began), (1, began), (2, earlier)] {
            write_sized(
                &deps.join(format!("{app}.{index}.rcgu.o")),
                10_000,
                when + minutes(1),
            );
        }
        write_at(
            &deps.join("app-1111111111111111"),
            "",
            Some(began + minutes(1)),
        );
        invoked(&profile, "app-1111111111111111", began);
        fingerprint(
            &profile,
            "app-1111111111111111",
            2,
            &[],
            Some(began + minutes(2)),
        );

        let leftover = deps.join(format!("{app}.2.rcgu.o"));
        let replaced_room = size_of(&changed_before) + size_of(&leftover);
        let before = size_of(target.path());
        let dry = prune_unused(target.path(), None, true).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(size_of(target.path()), before, "a dry run deletes nothing");
        let done = prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            names_in(&deps),
            [
                "app-1111111111111111",
                "app-1111111111111111.app.89abcdef01234567-cgu.0.rcgu.o",
                "app-1111111111111111.app.89abcdef01234567-cgu.1.rcgu.o",
                "font-0123456789abcdef",
                "font-0123456789abcdef.aaaa.1new111.rcgu.o",
                "font-0123456789abcdef.bbbb.1new111.rcgu.o",
                "font-0123456789abcdef.d",
            ]
        );
        assert_eq!((done.replaced_entries, done.in_rlib_entries), (3, 0));
        // The reused file keeps its room under the new mark, so deleting
        // its old name frees nothing; the incremental cache's names of the
        // kept files free nothing either. The report says what the disk got
        // back, and the dry run says the same before anything goes.
        assert_eq!(done.freed_bytes, before - size_of(target.path()));
        assert_eq!(
            (dry.freed_bytes, dry.removed_entries, dry.replaced_bytes),
            (done.freed_bytes, done.removed_entries, done.replaced_bytes)
        );
        assert_eq!(done.replaced_bytes, replaced_room);
    }

    #[test]
    fn a_librarys_loose_object_files_go_and_its_rlib_stays() {
        // The case of 2026-11-07: once the earlier builds' object files had
        // gone, target/debug still held 7,184 loose object files of
        // libraries (1.8 GB). A program that uses loveletter_font records
        // the files inside its rlib, so nothing reads the loose ones. A test
        // program and a proc macro record their own object files by path,
        // and so does a crate that is both an rlib and a shared library.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let deps = profile.join("deps");
        let now = SystemTime::now();
        let minutes = |m: u64| Duration::from_secs(m * 60);
        let began = now - minutes(60);
        let earlier = now - minutes(300);
        // The library's latest build wrote one object file and reused
        // another, which an earlier build wrote beside a third. rustc's
        // incremental cache links the latest build's files too.
        let font = "font-0123456789abcdef";
        let changed_before = deps.join(format!("{font}.aaaa.0old000.rcgu.o"));
        let reused_before = deps.join(format!("{font}.bbbb.0old000.rcgu.o"));
        let changed_now = deps.join(format!("{font}.aaaa.1new111.rcgu.o"));
        let reused_now = deps.join(format!("{font}.bbbb.1new111.rcgu.o"));
        write_sized(&changed_before, 20_000, earlier);
        write_sized(&reused_before, 30_000, earlier);
        hard_link(&reused_before, &reused_now);
        write_sized(&changed_now, 20_000, began + minutes(1));
        hard_link(&changed_now, &profile.join("incremental/font-x/s-1/aaaa.o"));
        hard_link(&reused_now, &profile.join("incremental/font-x/s-1/bbbb.o"));
        write_sized(
            &deps.join("libfont-0123456789abcdef.rlib"),
            50_000,
            began + minutes(2),
        );
        write_sized(
            &deps.join("libfont-0123456789abcdef.rmeta"),
            1_000,
            began + minutes(1),
        );
        write_at(
            &deps.join(format!("{font}.d")),
            "",
            Some(began + minutes(2)),
        );
        invoked(&profile, font, began);
        fingerprint(&profile, font, 1, &[], Some(began + minutes(2)));
        // Each of these keeps its latest build's object file, and loses the
        // one that an earlier build left.
        for (own, (unit, outputs)) in (2..).zip([
            ("cli-1111111111111111", &["cli-1111111111111111"][..]),
            (
                "derive-2222222222222222",
                &["libderive-2222222222222222.dylib"],
            ),
            (
                "both-3333333333333333",
                &[
                    "libboth-3333333333333333.rlib",
                    "libboth-3333333333333333.dylib",
                ],
            ),
        ]) {
            write_sized(
                &deps.join(format!("{unit}.cccc.0old000.rcgu.o")),
                1_000,
                earlier,
            );
            write_sized(
                &deps.join(format!("{unit}.cccc.1new111.rcgu.o")),
                1_000,
                began + minutes(1),
            );
            for output in outputs {
                write_sized(&deps.join(output), 1_000, began + minutes(2));
            }
            invoked(&profile, unit, began);
            fingerprint(&profile, unit, own, &[], Some(began + minutes(2)));
        }

        // The incremental cache goes with the prune, so every name of the
        // library's object files goes, and each frees its room once.
        let in_rlib_room =
            size_of(&changed_before) + size_of(&reused_before) + size_of(&changed_now);
        let before = size_of(target.path());
        let dry = prune_unused(target.path(), None, true).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(size_of(target.path()), before, "a dry run deletes nothing");
        let done = prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            names_in(&deps),
            [
                "both-3333333333333333.cccc.1new111.rcgu.o",
                "cli-1111111111111111",
                "cli-1111111111111111.cccc.1new111.rcgu.o",
                "derive-2222222222222222.cccc.1new111.rcgu.o",
                "font-0123456789abcdef.d",
                "libboth-3333333333333333.dylib",
                "libboth-3333333333333333.rlib",
                "libderive-2222222222222222.dylib",
                "libfont-0123456789abcdef.rlib",
                "libfont-0123456789abcdef.rmeta",
            ]
        );
        assert_eq!((done.in_rlib_entries, done.replaced_entries), (4, 3));
        assert_eq!(done.in_rlib_bytes, in_rlib_room);
        assert_eq!(done.freed_bytes, before - size_of(target.path()));
        assert_eq!(
            (
                dry.freed_bytes,
                dry.removed_entries,
                dry.replaced_bytes,
                dry.in_rlib_bytes
            ),
            (
                done.freed_bytes,
                done.removed_entries,
                done.replaced_bytes,
                done.in_rlib_bytes
            )
        );
        let note = parts_note(&done, "were");
        assert!(note.contains("rlibs hold the same code"), "{note}");
    }

    #[test]
    fn a_build_in_progress_keeps_every_object_file() {
        // Other workers build in the same target directory. A build that
        // runs, or that stopped, has begun after the files of the unit's
        // last finished build were written. Cargo emptied the fingerprint
        // when it decided to build the unit again. A library keeps its
        // object files then too: rustc writes them before the rlib, and the
        // rlib on the disk is the one from the last finished build.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let deps = profile.join("deps");
        let now = SystemTime::now();
        let minutes = |m: u64| Duration::from_secs(m * 60);
        let finished_build = now - minutes(60);
        let running_build = now - minutes(10);
        let mut number = 0;
        for library in [true, false] {
            for stands in ["running", "failed", "not emptied"] {
                number += 1;
                let unit = format!("font-{number:016x}");
                write_sized(
                    &deps.join(format!("{unit}.aaaa.0old000.rcgu.o")),
                    1_000,
                    now - minutes(300),
                );
                write_sized(
                    &deps.join(format!("{unit}.aaaa.1fin111.rcgu.o")),
                    1_000,
                    finished_build + minutes(1),
                );
                write_at(&deps.join(format!("{unit}.d")), "", Some(finished_build));
                let output = if library {
                    format!("libfont-{number:016x}.rlib")
                } else {
                    unit.clone()
                };
                write_at(&deps.join(output), "", Some(finished_build + minutes(1)));
                invoked(&profile, &unit, running_build);
                let fingerprints = profile.join(".fingerprint").join(&unit);
                match stands {
                    // Running: the build has written one object file of its
                    // own. Failed: the same, with nothing written yet.
                    "running" | "failed" => {
                        write_at(&fingerprints.join("lib-x"), "", Some(running_build));
                        write_at(
                            &fingerprints.join("lib-x.json"),
                            r#"{"deps":[]}"#,
                            Some(running_build),
                        );
                    }
                    // A cargo that did not empty the fingerprint: it still
                    // holds the hash of the finished build, written before
                    // this build began.
                    _ => fingerprint(
                        &profile,
                        &unit,
                        number,
                        &[],
                        Some(finished_build + minutes(2)),
                    ),
                }
                if stands != "failed" {
                    write_sized(
                        &deps.join(format!("{unit}.aaaa.2run222.rcgu.o")),
                        1_000,
                        running_build + minutes(1),
                    );
                }
            }
        }
        let before = names_in(&deps);
        let pruned = prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(names_in(&deps), before);
        assert_eq!((pruned.replaced_entries, pruned.in_rlib_entries), (0, 0));
    }

    #[test]
    fn a_build_that_reused_every_object_file_keeps_only_those() {
        // The case of 2026-11-07: cargo built loveletter-format again 28
        // times because a crate that it depends on changed. Each time rustc
        // linked every object file from its cache under a new mark, so no
        // file was newer than the build, and the prune could not tell the
        // mark. A file that the build linked changed when it was linked.
        // A library loses all its object files anyway, so this is the
        // case of a test program, which records its own by path.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let deps = profile.join("deps");
        let hour_ago = SystemTime::now() - Duration::from_secs(3_600);
        write_at(&deps.join("font-0123456789abcdef"), "", Some(hour_ago));
        let dropped = deps.join("font-0123456789abcdef.aaaa.0old000.rcgu.o");
        let reused = deps.join("font-0123456789abcdef.bbbb.0old000.rcgu.o");
        write_sized(&dropped, 1_000, hour_ago);
        write_sized(&reused, 1_000, hour_ago);
        // No program can set a change time, so the build begins after a
        // pause, and links the reused file after another.
        std::thread::sleep(Duration::from_millis(20));
        invoked(&profile, "font-0123456789abcdef", SystemTime::now());
        std::thread::sleep(Duration::from_millis(20));
        hard_link(
            &reused,
            &deps.join("font-0123456789abcdef.bbbb.1new111.rcgu.o"),
        );
        fingerprint(&profile, "font-0123456789abcdef", 1, &[], None);
        let pruned = prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        // The reused file's old name stays with the new one; deleting it
        // would free nothing.
        assert_eq!(
            names_in(&deps),
            [
                "font-0123456789abcdef",
                "font-0123456789abcdef.bbbb.0old000.rcgu.o",
                "font-0123456789abcdef.bbbb.1new111.rcgu.o"
            ]
        );
        assert_eq!(pruned.replaced_entries, 1);
    }

    #[test]
    fn a_copy_built_against_a_crate_that_is_gone_goes() {
        // The case of 2026-11-07: 100 of 356 programs and proc macros named
        // an rlib that was gone. Six proc macros named syn, whose
        // fingerprint folder was gone too. Each was the newest copy of its
        // name, and cargo would build each again before any build used it.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path();
        let debug = root.join("debug");
        let instrumented = root.join("instrumented/debug");
        let other = root.join("x86_64-unknown-linux-gnu/debug");
        // Cargo's record of the compiler marks the top of a target directory.
        write_at(&root.join(".rustc_info.json"), "{}", None);
        write_at(&root.join("instrumented/.rustc_info.json"), "{}", None);
        let now = SystemTime::now();
        for (profile, file) in [
            (&debug, "libderive-2222222222222222.dylib"),
            (&debug, "cli-3333333333333333"),
            (&debug, "app-4444444444444444"),
            (&debug, "libserde-5555555555555555.rlib"),
            (&debug, "old-6666666666666666"),
            (&debug, "lone-8888888888888888"),
            (&debug, "libtime-aaaaaaaaaaaaaaaa.rlib"),
            (&debug, "libserde_derive-cccccccccccccccc.dylib"),
            (&instrumented, "libplist-9999999999999999.rlib"),
            (&other, "tool-bbbbbbbbbbbbbbbb"),
        ] {
            write_sized(&profile.join("deps").join(file), 1_000, now);
        }
        let lib = |profile: &Path, folder: &str, own: u64, built_against: &[(u64, &str, u64)]| {
            fingerprint_of(profile, folder, "lib-x", Some(own), built_against, None);
        };
        // syn is gone: neither its rlib nor its fingerprint folder is left.
        // The macro built against it goes, and so does the test built
        // against the macro.
        lib(&debug, "derive-2222222222222222", 22, &[(1, "syn", 11)]);
        lib(&debug, "cli-3333333333333333", 33, &[(2, "derive", 22)]);
        lib(&debug, "app-4444444444444444", 44, &[(5, "serde", 55)]);
        lib(&debug, "serde-5555555555555555", 55, &[]);
        // font left its fingerprint behind, but none of its outputs.
        lib(&debug, "old-6666666666666666", 66, &[(7, "font", 77)]);
        lib(&debug, "font-7777777777777777", 77, &[]);
        lib(&debug, "time-aaaaaaaaaaaaaaaa", 1010, &[]);
        lib(&debug, "serde_derive-cccccccccccccccc", 1212, &[]);
        // The instrumented build is a target directory of its own. Its
        // crates from crates.io carry the same fingerprints as the plain
        // build's, but it cannot use the plain build's copies.
        lib(
            &instrumented,
            "plist-9999999999999999",
            99,
            &[(10, "time", 1010)],
        );
        // A build for another platform runs its macros from the host's.
        lib(
            &other,
            "tool-bbbbbbbbbbbbbbbb",
            1111,
            &[(12, "serde_derive", 1212)],
        );
        // lone-8888888888888888 has no fingerprint folder at all.
        let unusable = [
            debug.join("deps/libderive-2222222222222222.dylib"),
            debug.join("deps/cli-3333333333333333"),
            debug.join("deps/old-6666666666666666"),
            debug.join("deps/lone-8888888888888888"),
            instrumented.join("deps/libplist-9999999999999999.rlib"),
        ];
        let room: u64 = unusable.iter().map(|p| size_of(p)).sum();
        let before = size_of(root);
        let dry = prune_unused(root, None, true).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(size_of(root), before, "a dry run deletes nothing");
        let done = prune(root).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            names_in(&debug.join("deps")),
            [
                "app-4444444444444444",
                "libserde-5555555555555555.rlib",
                "libserde_derive-cccccccccccccccc.dylib",
                "libtime-aaaaaaaaaaaaaaaa.rlib"
            ]
        );
        assert!(names_in(&instrumented.join("deps")).is_empty());
        assert_eq!(names_in(&other.join("deps")), ["tool-bbbbbbbbbbbbbbbb"]);
        // The fingerprints of the deleted copies go with them, and so does
        // font's, whose outputs were gone before the prune.
        assert_eq!(
            names_in(&debug.join(".fingerprint")),
            [
                "app-4444444444444444",
                "serde-5555555555555555",
                "serde_derive-cccccccccccccccc",
                "time-aaaaaaaaaaaaaaaa"
            ]
        );
        assert!(names_in(&instrumented.join(".fingerprint")).is_empty());
        assert_eq!(done.unusable_entries, 5);
        assert_eq!(done.unusable_bytes, room);
        assert_eq!(done.freed_bytes, before - size_of(root));
        assert_eq!(
            (dry.freed_bytes, dry.unusable_bytes, dry.unusable_entries),
            (done.freed_bytes, done.unusable_bytes, done.unusable_entries)
        );
        let note = parts_note(&done, "were");
        assert!(
            note.contains("a crate that they were built against is gone"),
            "{note}"
        );
    }

    #[test]
    fn a_copy_stays_after_its_dependency_failed_to_build() {
        // Cargo empties a unit's fingerprint when it begins to build the
        // unit again, and fills it when the build ends. A build that failed
        // or stopped leaves it empty, beside the outputs of the last build
        // that finished. The prune cannot read which fingerprint such a
        // dependency carries, so the copies built against it stay.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path();
        let debug = root.join("debug");
        write_at(&root.join(".rustc_info.json"), "{}", None);
        let now = SystemTime::now();
        for file in [
            "libserde-1111111111111111.rlib",
            "xtask-2222222222222222",
            "libgtk4-3333333333333333.rlib",
            "libgtk4-4444444444444444.rlib",
            "app-5555555555555555",
            "ui-6666666666666666",
            "libfoo-8888888888888888.rlib",
            "fmt-dddddddddddddddd",
            "font-eeeeeeeeeeeeeeee",
        ] {
            write_sized(&debug.join("deps").join(file), 1_000, now);
        }
        write_sized(&debug.join("build/foo-7777777777777777/output"), 100, now);
        // serde's build failed.
        fingerprint_of(
            &debug,
            "serde-1111111111111111",
            "lib-serde",
            None,
            &[],
            None,
        );
        fingerprint_of(
            &debug,
            "xtask-2222222222222222",
            "bin-xtask",
            Some(22),
            &[(1, "serde", 11)],
            None,
        );
        // ui renamed gtk4 to gtk, and the build of its gtk4 failed. The
        // package's hash names gtk4 in app's fingerprint.
        fingerprint_of(&debug, "gtk4-3333333333333333", "lib-gtk4", None, &[], None);
        fingerprint_of(
            &debug,
            "gtk4-4444444444444444",
            "lib-gtk4",
            Some(44),
            &[],
            None,
        );
        fingerprint_of(
            &debug,
            "app-5555555555555555",
            "bin-app",
            Some(55),
            &[(3, "gtk", 44)],
            None,
        );
        fingerprint_of(
            &debug,
            "ui-6666666666666666",
            "bin-ui",
            Some(66),
            &[(3, "gtk", 33)],
            None,
        );
        // foo's build script stopped while it ran. The library names the
        // run of its build script `build_script_build`.
        fingerprint_of(
            &debug,
            "foo-7777777777777777",
            "run-build-script-build-script-build",
            None,
            &[],
            None,
        );
        fingerprint_of(
            &debug,
            "foo-8888888888888888",
            "lib-foo",
            Some(88),
            &[(9, "build_script_build", 77)],
            None,
        );
        // An emptied library with no outputs left is old wreckage: nothing
        // can be built against it now. A test is never a dependency. So the
        // program built against a font that is gone goes.
        fingerprint_of(&debug, "font-cccccccccccccccc", "lib-font", None, &[], None);
        fingerprint_of(
            &debug,
            "font-eeeeeeeeeeeeeeee",
            "test-lib-font",
            None,
            &[],
            None,
        );
        fingerprint_of(
            &debug,
            "fmt-dddddddddddddddd",
            "bin-fmt",
            Some(1313),
            &[(12, "font", 1212)],
            None,
        );
        let pruned = prune(root).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            names_in(&debug.join("deps")),
            [
                "app-5555555555555555",
                "font-eeeeeeeeeeeeeeee",
                "libfoo-8888888888888888.rlib",
                "libgtk4-3333333333333333.rlib",
                "libgtk4-4444444444444444.rlib",
                "libserde-1111111111111111.rlib",
                "ui-6666666666666666",
                "xtask-2222222222222222"
            ]
        );
        assert!(debug.join("build/foo-7777777777777777").is_dir());
        assert_eq!(pruned.unusable_entries, 1);
    }

    #[test]
    fn a_copy_stays_while_its_dependency_is_being_built() {
        // Another worker builds the host's copies of serde_derive and syn,
        // under the hashes of copies that an earlier prune deleted. Cargo
        // made serde_derive's fingerprint folder, emptied syn's fingerprint,
        // and holds the host profile's lock. A build for another platform
        // runs its macros from the host's profile.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path();
        let host = root.join("debug");
        let other = root.join("x86_64-unknown-linux-gnu/debug");
        write_at(&root.join(".rustc_info.json"), "{}", None);
        let now = SystemTime::now();
        for file in [
            "tool-1111111111111111",
            "tool-2222222222222222",
            "tool-5555555555555555",
        ] {
            write_sized(&other.join("deps").join(file), 1_000, now);
        }
        fs::create_dir_all(host.join(".fingerprint/serde_derive-3333333333333333"))
            .unwrap_or_else(|e| panic!("{e}"));
        fingerprint_of(&host, "syn-4444444444444444", "lib-syn", None, &[], None);
        for (folder, own, built_against) in [
            ("tool-1111111111111111", 11, (1, "serde_derive", 33)),
            ("tool-2222222222222222", 22, (2, "syn", 44)),
            // Nothing builds regex, so the copy built against it goes.
            ("tool-5555555555555555", 55, (3, "regex", 66)),
        ] {
            fingerprint_of(
                &other,
                folder,
                "bin-tool",
                Some(own),
                &[built_against],
                None,
            );
        }
        write_at(&host.join(".cargo-lock"), "", None);
        let lock = File::options()
            .read(true)
            .write(true)
            .open(host.join(".cargo-lock"))
            .unwrap_or_else(|e| panic!("{e}"));
        lock.lock().unwrap_or_else(|e| panic!("{e}"));
        let pruned = prune(root).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(pruned.busy_profiles, std::slice::from_ref(&host));
        assert_eq!(
            names_in(&other.join("deps")),
            ["tool-1111111111111111", "tool-2222222222222222"]
        );
        // The build ended without finishing either, so the copies built
        // against them go.
        drop(lock);
        let pruned = prune(root).unwrap_or_else(|e| panic!("{e}"));
        assert!(names_in(&other.join("deps")).is_empty());
        assert_eq!(pruned.unusable_entries, 2);
    }

    /// Lock a profile directory's build lock as a running cargo does, and
    /// hold it until the file is dropped.
    fn hold_as_a_build(profile: &Path) -> File {
        let path = profile.join(".cargo-build-lock");
        write_at(&path, "", None);
        let file = File::options()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap_or_else(|e| panic!("{e}"));
        file.lock().unwrap_or_else(|e| panic!("{e}"));
        file
    }

    /// Whether a build could take every cargo lock of the profile now.
    fn a_build_could_start(profile: &Path) -> bool {
        CARGO_LOCKS.iter().all(|name| {
            let Ok(file) = File::options()
                .read(true)
                .write(true)
                .open(profile.join(name))
            else {
                return true;
            };
            try_lock_for_a_moment(&file).is_ok_and(|taken| taken)
        })
    }

    /// A profile directory with two copies of serde: the newest and one
    /// built five hours before it, which the prune deletes.
    fn two_copies_of_serde(profile: &Path) -> PathBuf {
        let hours_ago = Some(SystemTime::now() - Duration::from_secs(5 * 60 * 60));
        let older = profile.join("deps/libserde-1111111111111111.rlib");
        write_at(&older, "", hours_ago);
        write_at(
            &profile.join("deps/libserde-2222222222222222.rlib"),
            "",
            None,
        );
        fingerprint(profile, "serde-1111111111111111", 11, &[], hours_ago);
        fingerprint(profile, "serde-2222222222222222", 22, &[], None);
        older
    }

    #[test]
    fn the_prune_holds_cargos_locks_while_it_prunes() {
        // A build that starts while the prune works waits for it, as it
        // would wait for another build.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        fs::create_dir_all(profile.join(".fingerprint")).unwrap_or_else(|e| panic!("{e}"));
        let held = lock_profile(&profile, None)
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|| panic!("no build holds the directory"));
        assert!(!a_build_could_start(&profile));
        drop(held);
        assert!(a_build_could_start(&profile));
    }

    #[test]
    fn a_gate_waits_for_the_build_that_holds_a_profile() {
        // Other workers build in target/debug much of the time. By hand,
        // the prune leaves the directory alone; a gate waits for the build.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let older = two_copies_of_serde(&profile);
        let build = hold_as_a_build(&profile);
        let by_hand = prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(by_hand.busy_profiles, std::slice::from_ref(&profile));
        assert!(older.exists());
        let build_time = Duration::from_millis(300);
        let ends = std::thread::spawn(move || {
            std::thread::sleep(build_time);
            drop(build);
        });
        let started = Instant::now();
        let gate = prune_target(
            target.path(),
            None,
            false,
            Some(started + Duration::from_secs(60)),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(started.elapsed() >= build_time, "{:?}", started.elapsed());
        assert!(gate.busy_profiles.is_empty());
        assert!(!older.exists());
        assert!(!profile.join(".fingerprint/serde-1111111111111111").exists());
        ends.join()
            .unwrap_or_else(|_| panic!("the build thread panicked"));
    }

    #[test]
    fn a_gate_stops_waiting_at_its_limit() {
        // A build that runs past the limit keeps its directory, and the
        // prune lets go of the lock that it was waiting for.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let older = two_copies_of_serde(&profile);
        let build = hold_as_a_build(&profile);
        let limit = Duration::from_millis(200);
        let started = Instant::now();
        let gate = prune_target(target.path(), None, false, Some(started + limit))
            .unwrap_or_else(|e| panic!("{e}"));
        let waited = started.elapsed();
        assert!(waited >= limit && waited < limit * 20, "{waited:?}");
        assert_eq!(gate.busy_profiles, std::slice::from_ref(&profile));
        assert!(gate.waited);
        assert!(older.exists());
        // The thread that waited for the lock takes it once the build
        // ends, and drops it at once.
        drop(build);
        let free_by = Instant::now() + Duration::from_secs(10);
        while !a_build_could_start(&profile) {
            assert!(Instant::now() < free_by, "the prune kept the lock");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_gate_prunes_the_free_profiles_and_holds_none_while_it_waits() {
        // A gate that waits for target/debug has already pruned
        // target/instrumented/debug, and holds none of its locks: a build
        // there need not wait for the prune.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path().to_path_buf();
        write_at(&root.join(".rustc_info.json"), "{}", None);
        write_at(&root.join("instrumented/.rustc_info.json"), "{}", None);
        let debug = root.join("debug");
        let instrumented = root.join("instrumented/debug");
        let older_in_debug = two_copies_of_serde(&debug);
        let older_instrumented = two_copies_of_serde(&instrumented);
        let build = hold_as_a_build(&debug);
        let gate = std::thread::spawn(move || {
            prune_target(
                &root,
                None,
                false,
                Some(Instant::now() + Duration::from_secs(60)),
            )
        });
        let pruned_by = Instant::now() + Duration::from_secs(10);
        while older_instrumented.exists() {
            assert!(
                Instant::now() < pruned_by,
                "the free profile was not pruned"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(a_build_could_start(&instrumented));
        assert!(older_in_debug.exists());
        drop(build);
        let pruned = gate
            .join()
            .unwrap_or_else(|_| panic!("the gate's prune panicked"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(pruned.busy_profiles.is_empty());
        assert!(!older_in_debug.exists());
    }

    #[test]
    fn a_build_scripts_run_is_not_an_older_copy_of_the_script() {
        // The Fresh/Dirty check of 2026-11-08: a build that stopped had
        // linked vergen-gitcl's build script again, five hours after the
        // script last ran. No crate that cargo had built used the run, and
        // cargo still called it Fresh.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let build = profile.join("build");
        let hours_ago = SystemTime::now() - Duration::from_secs(5 * 60 * 60);
        for file in ["output", "root-output", "stderr", "out/version.rs"] {
            write_sized(
                &build.join("vergen-gitcl-1111111111111111").join(file),
                10,
                hours_ago,
            );
        }
        // The run's folders keep the time of the run.
        let run = build.join("vergen-gitcl-1111111111111111");
        for folder in [run.join("out"), run] {
            set_time(&folder, hours_ago).unwrap_or_else(|e| panic!("{e}"));
        }
        let script = build.join("vergen-gitcl-2222222222222222");
        write_sized(
            &script.join("build_script_build-2222222222222222"),
            10,
            hours_ago,
        );
        write_at(&script.join("build-script-build"), "x", None);
        fingerprint_of(
            &profile,
            "vergen-gitcl-1111111111111111",
            "run-build-script-build-script-build",
            Some(11),
            &[(1, "build_script_build", 22)],
            Some(hours_ago),
        );
        fingerprint_of(
            &profile,
            "vergen-gitcl-2222222222222222",
            "build-script-build-script-build",
            Some(22),
            &[],
            Some(hours_ago),
        );
        prune(target.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            names_in(&build),
            [
                "vergen-gitcl-1111111111111111",
                "vergen-gitcl-2222222222222222"
            ]
        );
    }

    #[test]
    fn fingerprint_folders_without_outputs_go() {
        // The clone of 2026-11-08: target/debug kept 4,691 of its 6,315
        // fingerprint folders without outputs, 729 of them empty.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path();
        let debug = root.join("debug");
        let release = root.join("release");
        let month_ago = Some(SystemTime::now() - Duration::from_secs(30 * 24 * 60 * 60));
        write_at(&debug.join("deps/kept-1111111111111111"), "", None);
        fingerprint(&debug, "kept-1111111111111111", 11, &[], None);
        // A build stopped before it wrote the fingerprint.
        fs::create_dir_all(debug.join(".fingerprint/stopped-2222222222222222"))
            .unwrap_or_else(|e| panic!("{e}"));
        // A build failed: cargo emptied the fingerprint, and rustc wrote
        // nothing.
        fingerprint_of(
            &debug,
            "failed-3333333333333333",
            "lib-failed",
            None,
            &[],
            None,
        );
        // An earlier prune deleted the outputs.
        fingerprint(&debug, "old-4444444444444444", 44, &[], month_ago);
        // Rustdoc writes its pages to target/doc.
        fingerprint_of(
            &debug,
            "docs-5555555555555555",
            "doc-lib-docs",
            Some(55),
            &[],
            None,
        );
        // Cargo names a shared library of the workspace without a hash.
        write_at(&debug.join("deps/libshared.dylib"), "", None);
        write_at(&debug.join("deps/shared.d"), "", None);
        fingerprint(&debug, "shared-6666666666666666", 66, &[], None);
        // A build holds release and has made a folder for a crate that it
        // has not built yet.
        fs::create_dir_all(release.join(".fingerprint/busy-7777777777777777"))
            .unwrap_or_else(|e| panic!("{e}"));
        let _build = hold_as_a_build(&release);
        let dry = prune_unused(root, None, true).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            names_in(&debug.join(".fingerprint")).len(),
            6,
            "a dry run deletes nothing"
        );
        let done = prune(root).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            names_in(&debug.join(".fingerprint")),
            [
                "docs-5555555555555555",
                "kept-1111111111111111",
                "shared-6666666666666666"
            ]
        );
        assert_eq!(
            names_in(&release.join(".fingerprint")),
            ["busy-7777777777777777"]
        );
        assert_eq!(done.fingerprint_entries, 3);
        assert_eq!(done.removed_entries, 3);
        assert_eq!(
            (dry.fingerprint_entries, dry.fingerprint_bytes),
            (done.fingerprint_entries, done.fingerprint_bytes)
        );
        let note = parts_note(&done, "were");
        assert!(note.contains("fingerprint folders"), "{note}");
    }

    /// Write a file that a person can run, as cargo copies a program to the
    /// top of a profile directory.
    fn program_at(path: &Path, when: Option<SystemTime>) {
        write_at(path, "program", when);
        crate::file_metadata::set_runnable(path, true).unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn programs_that_no_build_makes_go_when_room_is_short() {
        // target/debug on 2026-11-08 held 17 programs from 09-30 to 10-14
        // (revlab, kernlab, starve, probe, repro …), 374 MB, whose sources
        // were gone. Cargo 1.99 copies a program to the top, so the number
        // of its names cannot tell whether a copy in deps is left.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let profile = target.path().join("debug");
        let month_ago = Some(SystemTime::now() - Duration::from_secs(30 * 24 * 60 * 60));
        program_at(&profile.join("revlab"), month_ago);
        write_at(&profile.join("revlab.d"), "deps", month_ago);
        // A build still makes this one: the newest copy of its name is in
        // deps.
        program_at(&profile.join("loveletter-ocr"), month_ago);
        write_at(
            &profile.join("deps/loveletter_ocr-1111111111111111"),
            "",
            None,
        );
        fingerprint(&profile, "loveletter-ocr-1111111111111111", 11, &[], None);
        // A program made this week, whose copy in deps is already gone.
        program_at(&profile.join("probe"), None);
        // A library at the top, and a file that nobody can run.
        write_at(&profile.join("libfont.rlib"), "", month_ago);
        write_at(&profile.join("notes"), "", month_ago);
        let by_hand = prune_and_report(target.path()).unwrap_or_else(|e| panic!("{e}"));
        let listed: Vec<&Path> = by_hand
            .old_programs
            .iter()
            .map(|p| p.path.as_path())
            .collect();
        assert_eq!(listed, [profile.join("revlab")]);
        assert!(by_hand.old_programs[0].bytes > 0);
        assert!(profile.join("revlab").exists(), "a prune by hand keeps it");
        let lines = old_programs_lines(&by_hand.old_programs);
        assert!(
            lines[0].contains("made this program at the top"),
            "{lines:?}"
        );
        assert!(lines[1].contains("revlab") && lines[1].contains("30 days ago"));
        let a_gate_with_room = prune_target(target.path(), None, false, Some(Instant::now()))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            a_gate_with_room.old_programs.is_empty(),
            "a gate with room does not look"
        );
        let before = unused_before(target.path())
            .unwrap_or_else(|| panic!("the fingerprints date the newest build"));
        let dry = prune_unused(target.path(), Some(before), true).unwrap_or_else(|e| panic!("{e}"));
        let short =
            prune_unused(target.path(), Some(before), false).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            names_in(&profile),
            [
                ".cargo-artifact-lock",
                ".cargo-build-lock",
                ".cargo-lock",
                ".fingerprint",
                "deps",
                "libfont.rlib",
                "loveletter-ocr",
                "notes",
                "probe"
            ]
        );
        assert_eq!(short.programs_entries, 2);
        assert_eq!(
            (dry.programs_entries, dry.programs_bytes),
            (short.programs_entries, short.programs_bytes)
        );
        let note = programs_note(&short, "were");
        assert!(note.contains("programs at the top"), "{note}");
    }

    /// A target directory as cargo leaves it: a debug, a release and an
    /// instrumented profile directory, each with two copies of serde.
    /// Returns the older copy in each.
    fn three_profiles(root: &Path) -> [PathBuf; 3] {
        write_at(&root.join(".rustc_info.json"), "{}", None);
        write_at(&root.join("instrumented/.rustc_info.json"), "{}", None);
        [
            two_copies_of_serde(&root.join("debug")),
            two_copies_of_serde(&root.join("release")),
            two_copies_of_serde(&root.join("instrumented/debug")),
        ]
    }

    /// What a gate did before it started: its result, the groups that it
    /// handed to a prune in the background, and how long it took.
    type GateRun = (Result<()>, Vec<(Vec<PathBuf>, bool)>, Duration);

    /// What a gate did before it started, with `free` as the free space
    /// that it reads each time, the last one again after them: its result,
    /// the groups that it handed to a prune in the background (with
    /// whether that prune waits for the gate too), and how long it took.
    /// Fails when the gate takes longer than `limit`.
    fn run_gate(
        target: &Path,
        builds_in: &'static [&'static str],
        free: Vec<u64>,
        limit: Duration,
    ) -> GateRun {
        let target = target.to_path_buf();
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let started = Instant::now();
            let read = std::cell::Cell::new(0);
            let free_space = |_: &Path| {
                let index = read.get().min(free.len() - 1);
                read.set(read.get() + 1);
                free.get(index).copied()
            };
            let mut handed = Vec::new();
            let result = {
                let mut background = |group: &[PathBuf], after_gate: bool| {
                    handed.push((group.to_vec(), after_gate));
                    Ok(PathBuf::from("the log"))
                };
                make_room_with(&target, builds_in, 15, &free_space, &mut background)
            };
            send.send((result, handed, started.elapsed())).ok();
        });
        receive
            .recv_timeout(limit)
            .unwrap_or_else(|_| panic!("the gate waited longer than {limit:?}"))
    }

    #[test]
    fn a_gate_with_room_hands_every_folder_to_the_background_and_starts_at_once() {
        // 2026-11-08 01:16: a gate waited 46 s for target/debug and 42 s
        // for target/release, with 85 GB free against a floor of 15 GB.
        // Later that day, gates with room still took 4.7 to 17.5 s to
        // prune the free folders and to add up the size of the build folder.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path();
        let [in_debug, in_release, instrumented] = three_profiles(root);
        let build = hold_as_a_build(&root.join("debug"));
        // `cargo xtask test` builds in instrumented/debug, so the prune
        // there waits for the gate.
        let (result, handed, _) = run_gate(
            root,
            &["instrumented/debug"],
            vec![u64::MAX],
            Duration::from_secs(60),
        );
        result.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            handed,
            [
                (vec![root.join("debug")], false),
                (vec![root.join("instrumented/debug")], true),
                (vec![root.join("release")], false),
            ]
        );
        assert!(
            in_debug.exists() && in_release.exists() && instrumented.exists(),
            "the gate itself deletes nothing"
        );
        assert!(a_build_could_start(&root.join("release")));
        assert!(a_build_could_start(&root.join("instrumented/debug")));
        drop(build);
    }

    #[test]
    fn a_gate_with_room_reads_the_free_space_once_and_nothing_else() {
        // Adding up the size of a 17 to 24 GB build folder took most of a
        // gate's start on 2026-11-08: the free space comes from df instead.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path();
        three_profiles(root);
        let reads = std::cell::Cell::new(0);
        let free_space = |_: &Path| {
            reads.set(reads.get() + 1);
            Some(u64::MAX)
        };
        let mut background = |_: &[PathBuf], _: bool| Ok(root.join("prune/x.log"));
        make_room_with(root, &[], 15, &free_space, &mut background)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn the_xtask_folder_is_a_group_of_its_own() {
        // `cargo xtask` builds in target/xtask, so that a gate never waits
        // for the builds in target/debug. A prune of that folder must not
        // wait for target/debug either.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path();
        write_at(&root.join(".rustc_info.json"), "{}", None);
        write_at(&root.join("xtask/.rustc_info.json"), "{}", None);
        for profile in ["debug", "xtask/debug", "aarch64-unknown-linux-gnu/debug"] {
            fs::create_dir_all(root.join(profile).join(".fingerprint"))
                .unwrap_or_else(|e| panic!("{e}"));
        }
        assert_eq!(
            profile_groups(&profile_dirs(root)),
            [
                vec![
                    root.join("debug"),
                    root.join("aarch64-unknown-linux-gnu/debug")
                ],
                vec![root.join("xtask/debug")],
            ]
        );
    }

    #[test]
    fn a_gate_leaves_a_held_folder_that_it_builds_in_until_it_ends() {
        // Another gate's build holds instrumented/debug, where this gate
        // builds too. A prune there before this gate ended could hold the
        // lock that this gate's build waits for.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path();
        let [_, _, instrumented] = three_profiles(root);
        let build = hold_as_a_build(&root.join("instrumented/debug"));
        let (result, handed, _) = run_gate(
            root,
            &["instrumented/debug"],
            vec![u64::MAX],
            Duration::from_secs(60),
        );
        result.unwrap_or_else(|e| panic!("{e}"));
        assert!(handed.contains(&(vec![root.join("instrumented/debug")], true)));
        assert!(instrumented.exists());
        drop(build);
    }

    #[test]
    fn a_gate_short_of_room_waits_for_the_held_folder_itself() {
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path().to_path_buf();
        let [in_debug, ..] = three_profiles(&root);
        let build = hold_as_a_build(&root.join("debug"));
        let build_time = Duration::from_millis(300);
        let ends = std::thread::spawn(move || {
            std::thread::sleep(build_time);
            drop(build);
        });
        // Under the floor at the start and after the free folders are
        // pruned, and enough room after the wait.
        let (result, handed, took) = run_gate(
            &root,
            &["instrumented/debug"],
            vec![0, 0, u64::MAX],
            Duration::from_secs(60),
        );
        result.unwrap_or_else(|e| panic!("{e}"));
        assert!(took >= build_time, "{took:?}");
        assert!(handed.is_empty());
        assert!(!in_debug.exists());
        ends.join()
            .unwrap_or_else(|_| panic!("the build thread panicked"));
    }

    #[test]
    fn a_gate_that_the_free_folders_give_room_hands_the_held_ones_to_the_background() {
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path();
        let [in_debug, in_release, _] = three_profiles(root);
        let build = hold_as_a_build(&root.join("debug"));
        // Under the floor at the start, and enough room once the free
        // folders are pruned.
        let (result, handed, _) = run_gate(
            root,
            &["instrumented/debug"],
            vec![0, u64::MAX],
            Duration::from_secs(60),
        );
        result.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(handed, [(vec![root.join("debug")], false)]);
        assert!(in_debug.exists(), "the gate deletes nothing under a build");
        assert!(
            !in_release.exists(),
            "the gate pruned the free folder itself"
        );
        drop(build);
    }

    /// Wait until the log holds `words`, for ten seconds at most, and give
    /// the log back.
    fn log_says(log: &Path, words: &str) -> String {
        let by = Instant::now() + Duration::from_secs(10);
        loop {
            let text = fs::read_to_string(log).unwrap_or_default();
            if text.contains(words) {
                return text;
            }
            assert!(Instant::now() < by, "the log never said {words:?}: {text}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_prune_in_the_background_prunes_the_held_folder_once_the_build_ends() {
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path().to_path_buf();
        let [in_debug, ..] = three_profiles(&root);
        let debug = root.join("debug");
        let build = hold_as_a_build(&debug);
        let background = {
            let (root, debug) = (root.clone(), debug.clone());
            std::thread::spawn(move || prune_in_background(&root, &debug, None))
        };
        let log = background_log(&root, &debug);
        assert_eq!(log, root.join("prune/debug.log"));
        let waiting = log_says(&log, "waits for it to end, for at most 60 min");
        // A second prune finds the first one waiting, and leaves at once.
        prune_in_background(&root, &debug, None).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(fs::read_to_string(&log).unwrap_or_default(), waiting);
        assert!(in_debug.exists());
        drop(build);
        background
            .join()
            .unwrap_or_else(|_| panic!("the prune panicked"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!in_debug.exists());
        let done = log_says(&log, "freed");
        assert!(done.contains("is free after"), "{done}");
        assert!(a_build_could_start(&debug));
    }

    #[test]
    fn the_last_prune_waits_for_the_prunes_in_the_background() {
        // A VM or a container shuts down once its run ends, and with it a
        // prune that is still at work.
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path().to_path_buf();
        let log = root.join("prune/debug.log");
        write_at(&log, "", None);
        let holder = File::open(&log).unwrap_or_else(|e| panic!("{e}"));
        holder.lock().unwrap_or_else(|e| panic!("{e}"));
        let releases = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(holder);
        });
        let started = Instant::now();
        wait_for_background(&root);
        assert!(started.elapsed() >= Duration::from_millis(250));
        releases
            .join()
            .unwrap_or_else(|_| panic!("the holder panicked"));
    }

    #[test]
    fn the_log_gives_the_time_in_utc() {
        let at = |seconds| utc_words(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(at(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(at(1_709_251_199), "2024-02-29 23:59:59 UTC");
        assert_eq!(at(1_794_089_764), "2026-11-07 22:16:04 UTC");
    }

    #[test]
    fn a_prune_in_the_background_waits_for_the_gate_that_builds_there() {
        let target = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = target.path().to_path_buf();
        let [_, _, instrumented] = three_profiles(&root);
        let profile = root.join("instrumented/debug");
        // The gate holds the writing end until it ends.
        let (mut reading, gate) = std::io::pipe().unwrap_or_else(|e| panic!("{e}"));
        let background = {
            let (root, profile) = (root.clone(), profile.clone());
            std::thread::spawn(move || prune_in_background(&root, &profile, Some(&mut reading)))
        };
        let log = background_log(&root, &profile);
        log_says(&log, "waits for the gate to end first");
        std::thread::sleep(Duration::from_millis(200));
        assert!(instrumented.exists(), "the gate still runs");
        assert!(
            a_build_could_start(&profile),
            "the gate's build need not wait"
        );
        drop(gate);
        background
            .join()
            .unwrap_or_else(|_| panic!("the prune panicked"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!instrumented.exists());
        log_says(&log, "the gate ended after");
    }
}

/// The free space a gate needs before it starts, in gigabytes, unless
/// `LOVELETTER_DISK_FLOOR_GB` says otherwise. A full disk breaks the
/// builds and the text recogniser in ways that look like test failures.
const DISK_FLOOR_GB: u64 = 15;

/// The free space that a gate needs, in gigabytes: `LOVELETTER_DISK_FLOOR_GB`,
/// else `DISK_FLOOR_GB`.
pub fn floor_gb() -> u64 {
    std::env::var("LOVELETTER_DISK_FLOOR_GB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DISK_FLOOR_GB)
}

/// The bytes free on the disk that holds `path`, as `df -Pk` reports them.
pub fn free_bytes(path: &Path) -> Option<u64> {
    // Windows has no `df`; PowerShell reads the drive's free space. The VM
    // runs the gates there, and the prune said it could not read it.
    if cfg!(windows) {
        let drive = path.components().next().and_then(|c| match c {
            std::path::Component::Prefix(prefix) => prefix
                .as_os_str()
                .to_str()
                .map(|p| p.trim_end_matches(':').to_owned()),
            _ => None,
        })?;
        let out = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!("(Get-PSDrive {drive}).Free"),
            ])
            .output()
            .ok()?;
        return String::from_utf8_lossy(&out.stdout).trim().parse().ok();
    }
    let out = std::process::Command::new("df")
        .arg("-Pk")
        .arg(path)
        .output()
        .ok()?;
    free_kilobytes_in(&String::from_utf8_lossy(&out.stdout)).map(|kb| kb * 1024)
}

/// The "Available" column of the last line of `df -Pk`.
fn free_kilobytes_in(df: &str) -> Option<u64> {
    df.lines().last()?.split_whitespace().nth(3)?.parse().ok()
}

/// How long a crate or test may go without a build before a gate that is
/// short of room deletes it. Two weeks keeps everything that the gates and
/// the people working on the tree build from week to week.
const UNUSED_FOR: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// Before a gate: make sure that the disk has room for it, and refuse to
/// start when it has less free space than the floor, naming what to delete.
/// A gate that starts on a nearly full disk fails halfway, and its failures
/// look like test failures. `builds_in` names the profile directories that
/// the gate builds in itself, relative to `target` (`instrumented/debug`).
///
/// With room above the floor, the gate reads the free space and nothing
/// else. It hands every group of profile directories to a prune in the
/// background and starts at once (see `prune_in_background`). The prune of a
/// group that the gate builds in waits for the gate to end. Short of room,
/// the gate prunes the free directories itself. When that is not enough, it
/// waits for the held directories, for `GATE_WAIT` in all. When the prune
/// leaves too little room, the gate also deletes what no build has used for
/// two weeks before it refuses. It keeps what a build of those two weeks
/// depends on, however old its files are.
pub fn make_room(target: &Path, builds_in: &[&str]) -> Result<()> {
    let floor_gb = floor_gb();
    let mut background =
        |group: &[PathBuf], after_gate: bool| start_in_background(target, group, after_gate);
    make_room_with(target, builds_in, floor_gb, &free_bytes, &mut background)
}

/// `make_room` with the floor, the reading of the free space and the start
/// of a prune in the background given, so that a test can give its own.
/// `background` starts the prune for a group and returns its log; its flag
/// says that the prune waits for this gate to end too.
fn make_room_with(
    target: &Path,
    builds_in: &[&str],
    floor_gb: u64,
    free_space: &dyn Fn(&Path) -> Option<u64>,
    background: &mut dyn FnMut(&[PathBuf], bool) -> Result<PathBuf>,
) -> Result<()> {
    let floor = floor_gb * 1024 * 1024 * 1024;
    let disk = target.parent().unwrap_or(target);
    let reading = free_space(disk);
    // A disk whose free space cannot be read counts as one with room: the
    // gate then has no reason to wait.
    let Some(mut free) = reading.filter(|free| *free < floor) else {
        if target.is_dir() {
            match reading {
                Some(free) => say!(
                    "prune: the disk has {} free, above the floor of {floor_gb} GB, so the gate starts at once.",
                    human(free)
                ),
                None => say!(
                    "prune: the free space on the disk could not be read, so the gate starts at once."
                ),
            }
            let groups = profile_groups(&profile_dirs(target));
            hand_off(target, builds_in, groups, background);
        }
        return Ok(());
    };
    let wait_until = Instant::now() + GATE_WAIT;
    if target.is_dir() {
        let started = Instant::now();
        let (mut pruned, held) = prune_free(target, None, OldPrograms::Ignore, false, true)?;
        free = free_space(disk).unwrap_or(free);
        let mut waited = Duration::ZERO;
        let mut handed = Vec::new();
        if free >= floor {
            handed = held.into_iter().map(|held| held.group).collect();
        } else if !held.is_empty() {
            say!(
                "prune: the disk has {} free, under the floor of {floor_gb} GB, so the gate waits for the builds that hold the other build folders before it starts",
                human(free)
            );
            // The waits have lines of their own; the report says how long
            // the prune itself took.
            for held in held {
                waited += wait_and_prune(&mut pruned, held, None, OldPrograms::Ignore, wait_until)?;
            }
            free = free_space(disk).unwrap_or(free);
        }
        report_notes(&pruned);
        let now = format!("The disk now has {} free.", human(free));
        report(
            target,
            &pruned,
            started.elapsed().saturating_sub(waited),
            &now,
        );
        hand_off(target, builds_in, handed, background);
    }
    if free < floor
        && let Some(before) = unused_before(target)
    {
        let unused = prune_target(target, Some(before), false, Some(wait_until))?;
        let now = free_space(disk).unwrap_or(free);
        report_notes(&unused);
        say!(
            "prune: the disk had {} free, under the floor of {floor_gb} GB, so the prune also deleted what no build in {} has used for two weeks ({} entries).{} It kept {} that the builds of those two weeks depend on. The disk now has {} free",
            human(free),
            target.display(),
            unused.removed_entries,
            programs_note(&unused, "were"),
            human(unused.kept_bytes),
            human(now),
        );
        free = now;
    }
    if free >= floor {
        return Ok(());
    }
    anyhow::bail!(
        "only {} is free on the disk, and a gate needs {floor_gb} GB: the build \
         folder alone holds {}. Delete what you no longer need (copies of fonts \
         in scratch folders, `target/instrumented`, which the next gate builds \
         again, or old Docker volumes), or set LOVELETTER_DISK_FLOOR_GB to start \
         anyway.{}",
        human(free),
        human(size_of(target)),
        worktree_builds(target),
    )
}

/// The worktrees beside the checkout that keeps `target` and that hold a
/// build folder of their own, as a sentence for the floor's message; empty
/// when there are none. Eight worktrees whose changes waited to be merged
/// held the room on 2026-11-22, and the message named everything else.
fn worktree_builds(target: &Path) -> String {
    let Some(root) = target.parent() else {
        return String::new();
    };
    let Ok(out) = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["worktree", "list", "--porcelain"])
        .output()
    else {
        return String::new();
    };
    let listed = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut worktrees = listed
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .map(PathBuf::from);
    // The first is the main checkout, whose build the next worktree copies;
    // the gate checkout keeps its build from merge to merge. Both stay.
    let Some(main) = worktrees.next() else {
        return String::new();
    };
    let gate = main.parent().map(|p| p.join("loveletter-gate"));
    let holding: Vec<String> = worktrees
        .filter(|path| Some(path) != gate.as_ref())
        .filter(|path| path.join("target.noindex").is_dir() || path.join("target").is_dir())
        .map(|path| path.display().to_string())
        .collect();
    if holding.is_empty() {
        return String::new();
    }
    // The folder and its link go together: a `target` link left behind
    // points at nothing, and every cargo command in that worktree then
    // fails with "Not a directory" (2026-11-22).
    format!(
        " These worktrees hold build folders of their own: {}. A worktree whose \
         change is merged goes with `cargo xtask merge <change> --remove`; one \
         whose tests are done needs no build folder to merge, so its \
         `target.noindex` and the `target` link to it can go together \
         (`rm -rf <worktree>/target.noindex <worktree>/target`).",
        holding.join(", ")
    )
}

/// Hand each group of profile directories to a prune in the background, and
/// say in one line which directories they take, which of them wait for this
/// gate to end, and where the logs are. A group waits for the gate when the
/// gate builds in one of its directories (`builds_in`, relative to `target`).
fn hand_off(
    target: &Path,
    builds_in: &[&str],
    groups: Vec<Vec<PathBuf>>,
    background: &mut dyn FnMut(&[PathBuf], bool) -> Result<PathBuf>,
) {
    if groups.is_empty() {
        return;
    }
    let own: Vec<PathBuf> = builds_in.iter().map(|p| target.join(p)).collect();
    let name = |profile: &PathBuf| {
        profile
            .strip_prefix(target)
            .unwrap_or(profile)
            .display()
            .to_string()
    };
    let (mut now, mut later, mut logs) = (Vec::new(), Vec::new(), None);
    for group in groups {
        let after_gate = group.iter().any(|p| own.contains(p));
        match background(&group, after_gate) {
            Ok(log) => {
                logs = log.parent().map(Path::to_path_buf);
                if after_gate {
                    later.extend(group.iter().map(|p| p.display().to_string()));
                } else {
                    now.extend(group.iter().map(name));
                }
            }
            Err(e) => say!(
                "prune: the prune of {} could not start in the background ({e:#}), so the next gate prunes it",
                group.iter().map(name).collect::<Vec<_>>().join(" and ")
            ),
        }
    }
    let mut sentences = Vec::new();
    if !now.is_empty() {
        sentences.push(format!(
            "a prune in the background takes each build folder in {} once no build holds it: {}.",
            target.display(),
            now.join(", ")
        ));
    }
    if !later.is_empty() {
        sentences.push(format!(
            "this gate builds in {} itself, so the prune there waits for the gate to end.",
            later.join(", ")
        ));
    }
    if let Some(logs) = logs {
        sentences.push(format!("the logs are in {}.", logs.display()));
        // After `prune:` the line goes on in lower case, as every other
        // does; each later sentence starts with a capital.
        let line: Vec<String> = sentences
            .iter()
            .enumerate()
            .map(|(index, sentence)| {
                let mut letters = sentence.chars();
                match letters.next() {
                    Some(first) if index > 0 => first.to_uppercase().chain(letters).collect(),
                    _ => sentence.clone(),
                }
            })
            .collect();
        say!("prune: {}", line.join(" "));
    }
}

/// Hand every group of profile directories under `target` to a prune in the
/// background, as a gate with room does, whatever room the disk has: for a
/// small folder that the gate does not need for room, such as a worktree's
/// own `target/xtask`. `builds_in` names the directories that the gate
/// builds in, relative to `target`; their prune waits for the gate to end.
pub fn prune_later(target: &Path, builds_in: &[&str]) {
    if !target.is_dir() {
        return;
    }
    let mut background =
        |group: &[PathBuf], after_gate: bool| start_in_background(target, group, after_gate);
    let groups = profile_groups(&profile_dirs(target));
    hand_off(target, builds_in, groups, &mut background);
}

/// Where the prune in the background writes its log for a profile
/// directory: `<target>/prune/debug.log` for `<target>/debug`, and
/// `<target>/prune/instrumented-debug.log` for `<target>/instrumented/debug`.
fn background_log(target: &Path, profile: &Path) -> PathBuf {
    let relative = profile.strip_prefix(target).unwrap_or(profile);
    let parts: Vec<String> = relative
        .components()
        .filter_map(|part| match part {
            std::path::Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    target
        .join(BACKGROUND_LOGS)
        .join(format!("{}.log", parts.join("-")))
}

/// Start `xtask prune --in-background` for a group of profile directories,
/// apart from the gate: in a process group of its own, so that Ctrl-C in the
/// gate's terminal does not stop it, with its output in its log. With
/// `after_gate`, the prune also waits for this gate to end. The gate keeps
/// the writing end of a pipe to it open until then. Returns the log's path.
fn start_in_background(target: &Path, group: &[PathBuf], after_gate: bool) -> Result<PathBuf> {
    let profile = group
        .first()
        .context("a group of build folders is never empty")?;
    let log_path = background_log(target, profile);
    if let Some(folder) = log_path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("create {}", folder.display()))?;
    }
    // The prune writes its log itself. The gate opens it for appending, so
    // that a prune that already waits for this folder keeps its log, while
    // a crash of the new one still lands there.
    let log = File::options()
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("open {}", log_path.display()))?;
    let program = std::env::current_exe().context("find the running xtask")?;
    let mut command = std::process::Command::new(program);
    command
        .arg("prune")
        .arg("--target-dir")
        .arg(target)
        .arg("--in-background")
        .arg(profile)
        .stdout(log.try_clone()?)
        .stderr(log);
    // A group of its own, so that a Ctrl-C to the gate does not stop the
    // prune.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0000_0200);
    if after_gate {
        command.arg("--after-gate").stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }
    let mut child = command
        .spawn()
        .context("start the prune in the background")?;
    if let Some(pipe) = child.stdin.take() {
        // The system closes the pipe when this process ends, however it
        // ends, and that tells the prune that the gate is over.
        std::mem::forget(pipe);
    }
    Ok(log_path)
}

/// The prune that a gate starts in the background for a group of profile
/// directories that a build holds (`xtask prune --in-background <profile>`,
/// with the group's first directory). It waits for the build to end, for
/// `BACKGROUND_WAIT` at most, and then prunes the group. With `gate`, the
/// gate builds in the group itself, so the prune first reads `gate` to its
/// end: the gate holds the other end open until it ends.
///
/// The prune writes what it does to its log (`background_log`). Only one
/// prune waits for a group at a time: it holds the log's lock, and a second
/// one that finds the lock taken leaves at once and writes nothing.
pub fn prune_in_background(
    target: &Path,
    profile: &Path,
    gate: Option<&mut dyn Read>,
) -> Result<()> {
    let started = Instant::now();
    let log_path = background_log(target, profile);
    if let Some(folder) = log_path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("create {}", folder.display()))?;
    }
    let log = File::options()
        .read(true)
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("open {}", log_path.display()))?;
    match log.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => return Ok(()),
        Err(fs::TryLockError::Error(e)) => {
            return Err(e).with_context(|| format!("lock {}", log_path.display()));
        }
    }
    log.set_len(0)
        .with_context(|| format!("empty {}", log_path.display()))?;
    let writer = log.try_clone()?;
    LOG.with_borrow_mut(|output| *output = Some(writer));
    // Write to the standard error again once this prune is over, whatever
    // the way out.
    struct BackToStandardError;
    impl Drop for BackToStandardError {
        fn drop(&mut self) {
            LOG.with_borrow_mut(|output| *output = None);
        }
    }
    let _back = BackToStandardError;
    say!(
        "prune in the background for {}, started by a gate at {}",
        profile.display(),
        utc_words(SystemTime::now()),
    );
    if let Some(gate) = gate {
        say!(
            "prune: the gate builds in {} itself, so the prune waits for the gate to end first",
            profile.display()
        );
        std::io::copy(gate, &mut std::io::sink()).context("wait for the gate to end")?;
        say!(
            "prune: the gate ended after {}",
            duration_words(started.elapsed())
        );
    }
    let groups = profile_groups(&profile_dirs(target));
    let Some(group) = groups
        .into_iter()
        .find(|group| group.contains(&profile.to_path_buf()))
    else {
        say!(
            "prune: {} holds no build any more, so there is nothing to prune",
            profile.display()
        );
        return Ok(());
    };
    let pruning = Instant::now();
    let mut pruned = Pruned::default();
    let mut waited = Duration::ZERO;
    let locks = lock_group(&group, None)?;
    if locks.iter().all(Option::is_some) {
        prune_group(&mut pruned, &group, locks, None, OldPrograms::Ignore)?;
    } else {
        let busy = group
            .iter()
            .zip(&locks)
            .filter(|(_, held)| held.is_none())
            .map(|(profile, _)| profile.clone())
            .collect();
        drop(locks);
        let held = Held { group, busy };
        let deadline = Instant::now() + BACKGROUND_WAIT;
        waited = wait_and_prune(&mut pruned, held, None, OldPrograms::Ignore, deadline)?;
    }
    report_notes(&pruned);
    // Nobody waits for this prune, so it can walk the folder for its size.
    let now = format!("It now holds {}.", human(size_of(profile)));
    report(
        profile,
        &pruned,
        pruning.elapsed().saturating_sub(waited),
        &now,
    );
    Ok(())
}

/// How long the last prune of a VM or a container waits for the prunes that
/// its gate left in the background. Once the gate has ended, they wait for
/// nothing else there, and each takes a few seconds.
const LAST_PRUNE_WAIT: Duration = Duration::from_secs(2 * 60);

/// Wait until no prune in the background works in `target`, for
/// `LAST_PRUNE_WAIT` at most: each one holds the lock of its log while it
/// runs. Say what was waited for.
pub fn wait_for_background(target: &Path) {
    let deadline = Instant::now() + LAST_PRUNE_WAIT;
    let logs = fs::read_dir(target.join(BACKGROUND_LOGS))
        .into_iter()
        .flatten();
    for log in logs.flatten() {
        let Ok(file) = File::open(log.path()) else {
            continue;
        };
        let started = Instant::now();
        match take_lock(file, Some(deadline)) {
            Ok(Some(_)) if started.elapsed() > A_MOMENT => say!(
                "prune: waited {} for the prune in the background that writes {}",
                duration_words(started.elapsed()),
                log.path().display()
            ),
            Ok(Some(_)) => {}
            _ => say!(
                "prune: the prune in the background that writes {} still runs, and is stopped when this machine shuts down",
                log.path().display()
            ),
        }
    }
}

/// A time in words, in UTC to the second: "2026-11-07 22:16:04 UTC". The
/// prune works the date out itself: a process that it started for the
/// clock would share the open lock files of the process for a moment.
fn utc_words(time: SystemTime) -> String {
    let seconds = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (days, of_day) = (seconds / 86_400, seconds % 86_400);
    // Howard Hinnant's `civil_from_days`, for the days since 1970-01-01:
    // the calendar repeats every 400 years, which are 146,097 days.
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // Months counted from March, so that February comes last.
    let from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * from_march + 2) / 5 + 1;
    let month = if from_march < 10 {
        from_march + 3
    } else {
        from_march - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        of_day / 3_600,
        of_day % 3_600 / 60,
        of_day % 60
    )
}

// Why not the CLI or the UI: no command or window runs xtask, and no test run
// can fill the disk to reach the floor.
#[cfg(test)]
mod disk_floor_tests {
    use super::*;

    #[test]
    fn the_free_space_is_read_off_the_last_line_of_df() {
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n\
                  /dev/disk3s5 970000000 930000000 16777216 99% /System/Volumes/Data\n";
        assert_eq!(free_kilobytes_in(df), Some(16_777_216));
        assert_eq!(free_kilobytes_in(""), None);
    }
}
