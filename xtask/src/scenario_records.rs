//! What a UI scenario that failed leaves on the disk, and what the run says
//! of it.
//!
//! A scenario that fails in a whole run runs once more, alone. The second
//! run prints over the first one: on 2026-11-27 three faults passed their
//! second run, and each time the output of the first run stood thousands of
//! lines up in the log, with nothing of what the app itself had written
//! (items 532 and 533). Each of the three was a fault of the app.
//!
//! So the first run is kept as it was. Its record is one folder under the
//! report's folder:
//!
//! - `target/coverage/failed/<platform>/<scenario>/` when the scenario
//!   failed, and failed again or did not run again;
//! - `target/coverage/came-and-went/<platform>/<scenario>/` when it passed
//!   its second run.
//!
//! The record holds what the first run printed (`output.txt`), the app's own
//! log where the app writes one (`app.log`, the Windows app), a few words on
//! the run (`about.txt`), and on Windows the last pictures of the VM's
//! screen (`screen-….png`). A scenario has one record: a new failure
//! replaces it, wherever it stood. The records are under `target/`, so git
//! never sees them, and `cargo xtask prune` deletes the old ones.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Where the record of a first run stands, by how the scenario ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The scenario failed, and its second run failed too or never came.
    Failed,
    /// The scenario passed its second run.
    CameAndWent,
}

/// Both places, for the code that looks through every record.
pub const PLACES: [Place; 2] = [Place::Failed, Place::CameAndWent];

impl Place {
    /// The folder of this place under the report's folder.
    pub fn folder(self) -> &'static str {
        match self {
            Place::Failed => "failed",
            Place::CameAndWent => "came-and-went",
        }
    }
}

/// What the first run printed, with the driver's steps and the tree.
pub const OUTPUT: &str = "output.txt";
/// The app's own log of that run.
pub const APP_LOG: &str = "app.log";
/// A few words on the run: the scenario, the time, the tree, the step.
pub const ABOUT: &str = "about.txt";

/// The folder of one scenario's record.
pub fn folder(report_dir: &Path, place: Place, platform: &str, scenario: &str) -> PathBuf {
    report_dir
        .join(place.folder())
        .join(platform)
        .join(scenario)
}

/// The record's folder as a run names it: from the top of the tree, the
/// same in a container, in a VM and on the machine that reads the line.
pub fn named(place: Place, platform: &str, scenario: &str) -> String {
    format!("target/coverage/{}/{platform}/{scenario}/", place.folder())
}

/// The first run of a scenario that failed.
pub struct FirstRun<'a> {
    pub platform: &'a str,
    pub scenario: &'a str,
    /// What the run printed.
    pub output: &'a str,
    /// What the app wrote into its own log, when it writes one.
    pub app_log: Option<&'a str>,
    /// The step that failed, when the output named one.
    pub step: Option<&'a str>,
    /// When the run was taken and from which tree, in words.
    pub taken: &'a str,
}

/// Remove a folder that may not be there.
fn remove(dir: &Path) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("remove {}", dir.display())),
    }
}

/// Keep the first run of a scenario that failed, in the place of the
/// failures. An older record of the same scenario goes, wherever it stood.
/// Returns the record's folder.
pub fn keep(report_dir: &Path, run: &FirstRun<'_>) -> Result<PathBuf> {
    for place in PLACES {
        remove(&folder(report_dir, place, run.platform, run.scenario))?;
    }
    let dir = folder(report_dir, Place::Failed, run.platform, run.scenario);
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    let write = |file: &str, text: &str| {
        std::fs::write(dir.join(file), text)
            .with_context(|| format!("write {}", dir.join(file).display()))
    };
    write(OUTPUT, run.output)?;
    if let Some(log) = run.app_log.filter(|log| !log.trim().is_empty()) {
        write(APP_LOG, log)?;
    }
    let step = run.step.unwrap_or("the output named no step");
    write(
        ABOUT,
        &format!(
            "scenario: {}\nplatform: {}\nfailed: {}\nat: {step}\n",
            run.scenario, run.platform, run.taken
        ),
    )?;
    Ok(dir)
}

/// Add to the record how the second run of its scenario ended. A record
/// whose scenario passed that run moves to the place of the faults that
/// came and went. Returns the place where the record now stands, or None
/// when the scenario has no record.
pub fn after_the_second_run(
    report_dir: &Path,
    platform: &str,
    scenario: &str,
    passed: bool,
) -> Result<Option<Place>> {
    use std::io::Write;
    let failed = folder(report_dir, Place::Failed, platform, scenario);
    if !failed.is_dir() {
        return Ok(None);
    }
    let ended = if passed { "passed" } else { "failed again" };
    std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(failed.join(ABOUT))
        .and_then(|mut about| writeln!(about, "run again alone: {ended}"))
        .with_context(|| format!("write {}", failed.join(ABOUT).display()))?;
    if !passed {
        return Ok(Some(Place::Failed));
    }
    let went = folder(report_dir, Place::CameAndWent, platform, scenario);
    remove(&went)?;
    if let Some(parent) = went.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    std::fs::rename(&failed, &went)
        .with_context(|| format!("move {} to {}", failed.display(), went.display()))?;
    Ok(Some(Place::CameAndWent))
}

/// What the run says once a first run is kept.
pub fn kept_line(platform: &str, scenario: &str) -> String {
    format!(
        "ui: the run of {scenario} that failed is kept in {}",
        named(Place::Failed, platform, scenario)
    )
}

/// What the run says of a record that could not be kept: the scenario goes
/// on to its second run all the same.
pub fn not_kept_line(scenario: &str, why: &str) -> String {
    format!("ui: the run of {scenario} that failed could not be kept: {why}")
}

/// A scenario with its record, as the lines at the end of a layer name it:
/// `editor (target/coverage/came-and-went/linux/editor/)`.
pub fn with_its_record(place: Place, platform: &str, scenario: &str) -> String {
    format!("{scenario} ({})", named(place, platform, scenario))
}

/// The words with which the Windows app starts a line of its log when XAML
/// reports an error that it could not handle (`log_what_xaml_cannot_handle`
/// in the app). A layout cycle is such an error: the window stops laying
/// out, and a scenario may pass all the same.
pub const XAML_GAVE_UP: &str = "XAML could not handle an error: ";

/// What XAML could not handle, from each such line of the app's `log`, in
/// the order of the log and without the time at the start of the line.
pub fn xaml_errors(log: &str) -> Vec<&str> {
    log.lines()
        .filter_map(|line| line.split_once(XAML_GAVE_UP))
        .map(|(_, error)| error.trim())
        .filter(|error| !error.is_empty())
        .collect()
}

/// The line for a scenario that passed while XAML gave up on an error in
/// the app: the first error, and how many more there were. None for a log
/// without such an error.
pub fn passed_with_xaml_errors(scenario: &str, log: &str) -> Option<String> {
    let errors = xaml_errors(log);
    let first = errors.first()?;
    let more = match errors.len() - 1 {
        0 => String::new(),
        1 => " (and 1 more such line)".to_owned(),
        n => format!(" (and {n} more such lines)"),
    };
    Some(format!(
        "ui: {scenario} passed, but its app's log says that XAML could not handle an error: {first}{more}"
    ))
}

/// How many of the last lines of the app's log a failure's block shows. The
/// record holds the whole log.
pub const LOG_LINES: usize = 60;

/// The app's log of a scenario that failed, for the failure's block: the
/// scenario's name, then the last lines of the log. None for an empty log.
pub fn app_log_block(scenario: &str, log: &str) -> Option<String> {
    let lines: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return None;
    }
    let shown = &lines[lines.len().saturating_sub(LOG_LINES)..];
    let title = if shown.len() < lines.len() {
        format!(
            "=== the app's log in {scenario}, its last {} lines of {} ===",
            shown.len(),
            lines.len()
        )
    } else {
        format!("=== the app's log in {scenario} ===")
    };
    Some(format!("{title}\n{}", shown.join("\n")))
}

/// One record that a run in a VM left, as it arrived on this Mac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrived {
    pub place: Place,
    pub platform: String,
    pub scenario: String,
}

/// Move the records that a VM's run left (`from`, laid out as the report's
/// folder: `failed/<platform>/<scenario>/`) into `report_dir`. Each one
/// replaces the older record of its scenario, wherever that stood.
pub fn take_in(from: &Path, report_dir: &Path) -> Result<Vec<Arrived>> {
    let folders = |dir: &Path| -> Vec<(String, PathBuf)> {
        let mut found: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    entry.path(),
                )
            })
            .collect();
        found.sort();
        found
    };
    let mut arrived = Vec::new();
    for place in PLACES {
        for (platform, of_platform) in folders(&from.join(place.folder())) {
            for (scenario, record) in folders(&of_platform) {
                for old in PLACES {
                    remove(&folder(report_dir, old, &platform, &scenario))?;
                }
                let into = folder(report_dir, place, &platform, &scenario);
                if let Some(parent) = into.parent() {
                    std::fs::create_dir_all(parent)
                        .with_context(|| format!("create {}", parent.display()))?;
                }
                move_folder(&record, &into)?;
                arrived.push(Arrived {
                    place,
                    platform: platform.clone(),
                    scenario,
                });
            }
        }
    }
    Ok(arrived)
}

/// Move a folder of plain files. A rename serves on one disk; the files
/// are copied when the two places are on different disks.
fn move_folder(from: &Path, into: &Path) -> Result<()> {
    if std::fs::rename(from, into).is_ok() {
        return Ok(());
    }
    std::fs::create_dir_all(into).with_context(|| format!("create {}", into.display()))?;
    for entry in std::fs::read_dir(from)
        .with_context(|| format!("read {}", from.display()))?
        .flatten()
    {
        if entry.path().is_file() {
            std::fs::copy(entry.path(), into.join(entry.file_name()))
                .with_context(|| format!("copy {}", entry.path().display()))?;
        }
    }
    remove(from)
}

/// What the run on the Mac says of the records that came from a VM, one
/// line a record. `pictures` is how many pictures of the screen joined it.
pub fn arrived_line(record: &Arrived, pictures: usize) -> String {
    let with = match pictures {
        0 => String::new(),
        1 => ", with the last picture of the VM's screen".to_owned(),
        n => format!(", with the last {n} pictures of the VM's screen"),
    };
    let what = match record.place {
        Place::Failed => "failed",
        Place::CameAndWent => "failed and then passed alone",
    };
    format!(
        "ui: {} {what}; the run that failed is kept in {}{with}",
        record.scenario,
        named(record.place, &record.platform, &record.scenario)
    )
}

/// The command for a Unix shell that packs the records under the folder
/// `coverage` of a VM's tree and writes the pack to its output. It writes
/// nothing when the run left no record.
pub fn pack_command(coverage: &str) -> String {
    let places: Vec<&str> = PLACES.iter().map(|place| place.folder()).collect();
    format!(
        "cd {coverage} 2>/dev/null || exit 0; set --; for d in {}; do [ -d \"$d\" ] && set -- \"$@\" \"$d\"; done; [ $# -gt 0 ] && tar -cf - \"$@\"; exit 0",
        places.join(" ")
    )
}

/// Unpack the records that a VM packed with `tar` (`packed`) and move them
/// into `report_dir` (see [`take_in`]).
pub fn take_in_packed(packed: &Path, report_dir: &Path) -> Result<Vec<Arrived>> {
    std::fs::create_dir_all(report_dir)
        .with_context(|| format!("create {}", report_dir.display()))?;
    // Unpacked beside the records, so that each one moves in whole.
    let staging = tempfile::tempdir_in(report_dir)?;
    let status = std::process::Command::new("tar")
        .arg("-xf")
        .arg(packed)
        .arg("-C")
        .arg(staging.path())
        .status()
        .context("run tar")?;
    if !status.success() {
        anyhow::bail!("tar could not unpack the records of the failed scenarios ({status})");
    }
    take_in(staging.path(), report_dir)
}

/// How many pictures of the screen a scenario keeps while it runs: the
/// last ones that differ from each other. The app leaves the screen when a
/// scenario fails, so the last picture alone may show the empty desktop.
pub const PICTURES: usize = 3;

/// The name of a picture of the screen, taken `seconds` after its scenario
/// started.
pub fn picture_name(seconds: u64) -> String {
    format!("screen-{seconds:04}s.png")
}

/// The pictures in `folder` that go, so that it holds the newest
/// [`PICTURES`]: the names sort by the time in them.
pub fn pictures_to_drop(folder: &Path) -> Vec<PathBuf> {
    let mut pictures: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "png"))
        .collect();
    pictures.sort();
    let extra = pictures.len().saturating_sub(PICTURES);
    pictures.truncate(extra);
    pictures
}

/// Move the pictures that were taken while `record`'s scenario ran
/// (`pictures`, one folder a scenario) into the record. Returns how many
/// moved.
pub fn add_pictures(pictures: &Path, report_dir: &Path, record: &Arrived) -> usize {
    let from = pictures.join(&record.scenario);
    let into = folder(report_dir, record.place, &record.platform, &record.scenario);
    let mut moved = 0;
    for entry in std::fs::read_dir(&from).into_iter().flatten().flatten() {
        let picture = entry.path();
        if picture.extension().is_some_and(|e| e == "png")
            && std::fs::rename(&picture, into.join(entry.file_name()))
                .or_else(|_| std::fs::copy(&picture, into.join(entry.file_name())).map(|_| ()))
                .is_ok()
        {
            moved += 1;
        }
    }
    moved
}

/// The records under `report_dir` in which no file changed since `before`:
/// what `cargo xtask prune` deletes.
pub fn older_than(report_dir: &Path, before: std::time::SystemTime) -> Vec<PathBuf> {
    let folders = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect()
    };
    let newest = |record: &Path| {
        std::fs::read_dir(record)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.metadata().ok()?.modified().ok())
            .max()
    };
    let mut old = Vec::new();
    for place in PLACES {
        for platform in folders(&report_dir.join(place.folder())) {
            for record in folders(&platform) {
                // A record without a file holds nothing to keep.
                if newest(&record).is_none_or(|changed| changed < before) {
                    old.push(record);
                }
            }
        }
    }
    old.sort();
    old
}

// Why not the CLI or the UI: no command or window runs xtask, and a record
// is written only when a UI scenario fails, which no test of the product
// may do on purpose. These tests give the code a failed run as text and
// read the folders that it leaves.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn first_run<'a>(scenario: &'a str, output: &'a str, log: Option<&'a str>) -> FirstRun<'a> {
        FirstRun {
            platform: "windows",
            scenario,
            output,
            app_log: log,
            step: Some("[glyph_absorb] quit: element `menu-quit` not found within 60s"),
            taken: "2026-11-27 12:39 UTC from 49c4cd2d",
        }
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    const LOG: &str = "   0.311s the window is at least 640 by 480 px\n  \
        41.070s XAML could not handle an error: Layout cycle detected. Layout could not complete. (0x802b0014)\n  \
        43.300s the window's thread ran no tick for 2.2 s\n";

    // Item 532: the cause of a failure stood in the app's log, three hours
    // and 3,000 lines away from the failure and under no scenario's name.
    #[test]
    fn a_failed_scenario_keeps_its_first_run_with_the_apps_log() {
        let root = tempfile::tempdir().unwrap();
        let report = root.path().join("target/coverage");
        let dir = keep(
            &report,
            &first_run("glyph_menus", "test quit ... FAILED\n", Some(LOG)),
        )
        .unwrap();
        assert_eq!(dir, report.join("failed/windows/glyph_menus"));
        assert_eq!(files(&dir), ["about.txt", "app.log", "output.txt"]);
        assert_eq!(
            std::fs::read_to_string(dir.join(OUTPUT)).unwrap(),
            "test quit ... FAILED\n"
        );
        assert_eq!(std::fs::read_to_string(dir.join(APP_LOG)).unwrap(), LOG);
        assert_eq!(
            std::fs::read_to_string(dir.join(ABOUT)).unwrap(),
            "scenario: glyph_menus\nplatform: windows\nfailed: 2026-11-27 12:39 UTC from 49c4cd2d\n\
             at: [glyph_absorb] quit: element `menu-quit` not found within 60s\n"
        );
        assert_eq!(
            kept_line("windows", "glyph_menus"),
            "ui: the run of glyph_menus that failed is kept in target/coverage/failed/windows/glyph_menus/"
        );
    }

    #[test]
    fn an_app_without_a_log_leaves_none_in_the_record() {
        let root = tempfile::tempdir().unwrap();
        let mut run = first_run("redraw", "out\n", None);
        run.platform = "linux";
        run.step = None;
        let dir = keep(root.path(), &run).unwrap();
        assert_eq!(files(&dir), ["about.txt", "output.txt"]);
        assert!(
            std::fs::read_to_string(dir.join(ABOUT))
                .unwrap()
                .ends_with("at: the output named no step\n")
        );
        // An empty log is no log.
        let dir = keep(root.path(), &first_run("redraw", "out\n", Some(" \n"))).unwrap();
        assert_eq!(files(&dir), ["about.txt", "output.txt"]);
    }

    // Item 533: a second run that passed erased the one reproduction.
    #[test]
    fn a_first_run_moves_to_came_and_went_when_the_second_run_passes() {
        let root = tempfile::tempdir().unwrap();
        let report = root.path();
        keep(report, &first_run("glyph_menus", "first\n", Some(LOG))).unwrap();
        let place = after_the_second_run(report, "windows", "glyph_menus", true).unwrap();
        assert_eq!(place, Some(Place::CameAndWent));
        let went = report.join("came-and-went/windows/glyph_menus");
        assert_eq!(files(&went), ["about.txt", "app.log", "output.txt"]);
        assert_eq!(
            std::fs::read_to_string(went.join(OUTPUT)).unwrap(),
            "first\n"
        );
        assert!(
            std::fs::read_to_string(went.join(ABOUT))
                .unwrap()
                .ends_with("run again alone: passed\n")
        );
        assert!(!report.join("failed/windows/glyph_menus").exists());
        assert_eq!(
            with_its_record(Place::CameAndWent, "windows", "glyph_menus"),
            "glyph_menus (target/coverage/came-and-went/windows/glyph_menus/)"
        );
    }

    #[test]
    fn a_first_run_stays_beside_the_failures_when_the_second_run_fails() {
        let root = tempfile::tempdir().unwrap();
        let report = root.path();
        keep(report, &first_run("glyph_menus", "first\n", None)).unwrap();
        let place = after_the_second_run(report, "windows", "glyph_menus", false).unwrap();
        assert_eq!(place, Some(Place::Failed));
        let failed = report.join("failed/windows/glyph_menus");
        assert!(
            std::fs::read_to_string(failed.join(ABOUT))
                .unwrap()
                .ends_with("run again alone: failed again\n")
        );
        assert!(!report.join("came-and-went").exists());
        // A scenario that kept no record has none to move.
        assert_eq!(
            after_the_second_run(report, "windows", "kern", true).unwrap(),
            None
        );
    }

    #[test]
    fn a_new_failure_replaces_the_record_of_its_scenario_wherever_it_stood() {
        let root = tempfile::tempdir().unwrap();
        let report = root.path();
        keep(report, &first_run("glyph_menus", "first\n", Some(LOG))).unwrap();
        after_the_second_run(report, "windows", "glyph_menus", true).unwrap();
        let dir = keep(report, &first_run("glyph_menus", "second\n", None)).unwrap();
        assert_eq!(files(&dir), ["about.txt", "output.txt"]);
        assert_eq!(
            std::fs::read_to_string(dir.join(OUTPUT)).unwrap(),
            "second\n"
        );
        assert!(!report.join("came-and-went/windows/glyph_menus").exists());
    }

    #[test]
    fn the_xaml_errors_are_cut_out_of_the_apps_log() {
        assert_eq!(
            xaml_errors(LOG),
            ["Layout cycle detected. Layout could not complete. (0x802b0014)"]
        );
        assert!(xaml_errors("   0.311s the window is at least 640 by 480 px\n").is_empty());
        assert!(xaml_errors("").is_empty());
    }

    // The words are the app's: when the app says it otherwise, no log holds
    // these words any more, and the runs would find nothing without a sign.
    #[test]
    fn the_windows_app_still_writes_the_words_that_the_runs_look_for() {
        let app = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../crates/loveletter-ui-windows/src/app.rs");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/windows-vm/run-ui.ps1");
        let words = XAML_GAVE_UP.trim_end();
        assert!(std::fs::read_to_string(app).unwrap().contains(words));
        assert!(std::fs::read_to_string(script).unwrap().contains(words));
    }

    #[test]
    fn a_scenario_that_passed_while_xaml_gave_up_gets_one_line() {
        assert_eq!(
            passed_with_xaml_errors("long_status_text", LOG).as_deref(),
            Some(
                "ui: long_status_text passed, but its app's log says that XAML could not handle an error: \
                 Layout cycle detected. Layout could not complete. (0x802b0014)"
            )
        );
        let twice = format!("{LOG}{LOG}{LOG}");
        assert!(
            passed_with_xaml_errors("long_status_text", &twice)
                .unwrap()
                .ends_with("(0x802b0014) (and 2 more such lines)")
        );
        assert_eq!(
            passed_with_xaml_errors("redraw", "   0.311s the window is at least 640 by 480 px\n"),
            None
        );
    }

    #[test]
    fn a_failures_block_shows_the_end_of_the_apps_log_under_the_scenarios_name() {
        let block = app_log_block("glyph_menus", LOG).unwrap();
        assert!(block.starts_with("=== the app's log in glyph_menus ===\n   0.311s the window"));
        assert!(block.ends_with("ran no tick for 2.2 s"));
        let long: String = (0..100).map(|n| format!("line {n}\n")).collect();
        let block = app_log_block("glyph_menus", &long).unwrap();
        assert!(block.starts_with(
            "=== the app's log in glyph_menus, its last 60 lines of 100 ===\nline 40\n"
        ));
        assert_eq!(app_log_block("glyph_menus", "\n"), None);
    }

    #[test]
    fn the_records_of_a_vm_arrive_and_replace_the_older_ones() {
        let root = tempfile::tempdir().unwrap();
        let report = root.path().join("mac/target/coverage");
        let vm = root.path().join("unpacked");
        // The Mac holds an older record of `kern` among the failures.
        let mut old = first_run("kern", "an older run\n", None);
        old.platform = "macos";
        keep(&report, &old).unwrap();
        // The VM's run: `kern` came and went, `editor` failed twice.
        let mut kern = first_run("kern", "kern, first\n", None);
        kern.platform = "macos";
        keep(&vm, &kern).unwrap();
        after_the_second_run(&vm, "macos", "kern", true).unwrap();
        let mut editor = first_run("editor", "editor, first\n", None);
        editor.platform = "macos";
        keep(&vm, &editor).unwrap();
        let arrived = take_in(&vm, &report).unwrap();
        let names: Vec<String> = arrived.iter().map(|a| arrived_line(a, 0)).collect();
        assert_eq!(
            names,
            [
                "ui: editor failed; the run that failed is kept in target/coverage/failed/macos/editor/",
                "ui: kern failed and then passed alone; the run that failed is kept in target/coverage/came-and-went/macos/kern/",
            ]
        );
        assert!(!report.join("failed/macos/kern").exists());
        assert_eq!(
            std::fs::read_to_string(report.join("came-and-went/macos/kern/output.txt")).unwrap(),
            "kern, first\n"
        );
        assert!(
            arrived_line(&arrived[0], 3)
                .ends_with("editor/, with the last 3 pictures of the VM's screen")
        );
        // Nothing came: nothing is said and nothing moves.
        assert!(
            take_in(&root.path().join("missing"), &report)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_record_from_the_windows_vm_takes_the_last_pictures_of_its_scenario() {
        let root = tempfile::tempdir().unwrap();
        let report = root.path().join("target/coverage");
        let pictures = root.path().join("screens");
        let of_scenario = pictures.join("glyph_menus");
        std::fs::create_dir_all(&of_scenario).unwrap();
        for seconds in [5, 40, 65, 130, 1205] {
            std::fs::write(of_scenario.join(picture_name(seconds)), "png").unwrap();
        }
        // The folder keeps the newest three while the scenario runs.
        let drop = pictures_to_drop(&of_scenario);
        assert_eq!(
            drop,
            [
                of_scenario.join("screen-0005s.png"),
                of_scenario.join("screen-0040s.png")
            ]
        );
        for picture in drop {
            std::fs::remove_file(picture).unwrap();
        }
        assert!(pictures_to_drop(&of_scenario).is_empty());
        let dir = keep(&report, &first_run("glyph_menus", "out\n", Some(LOG))).unwrap();
        let record = Arrived {
            place: Place::Failed,
            platform: "windows".into(),
            scenario: "glyph_menus".into(),
        };
        assert_eq!(add_pictures(&pictures, &report, &record), 3);
        assert_eq!(
            files(&dir),
            [
                "about.txt",
                "app.log",
                "output.txt",
                "screen-0065s.png",
                "screen-0130s.png",
                "screen-1205s.png"
            ]
        );
        // A scenario of which no picture was taken gets none.
        let other = Arrived {
            scenario: "kern".into(),
            ..record
        };
        assert_eq!(add_pictures(&pictures, &report, &other), 0);
    }

    #[test]
    fn the_records_of_a_vm_come_packed_and_only_the_places_that_exist_are_packed() {
        let root = tempfile::tempdir().unwrap();
        let vm = root.path().join("vm/target/coverage");
        let report = root.path().join("mac/target/coverage");
        let pack = |into: &Path| {
            let out = std::process::Command::new("sh")
                .arg("-c")
                .arg(pack_command(&vm.display().to_string()))
                .output()
                .unwrap();
            assert!(out.status.success());
            std::fs::write(into, &out.stdout).unwrap();
            out.stdout.len()
        };
        let packed = root.path().join("records.tar");
        // No run left a record: nothing is packed, and no folder is missed.
        assert_eq!(pack(&packed), 0);
        let mut kern = first_run("kern", "kern, first\n", None);
        kern.platform = "macos";
        keep(&vm, &kern).unwrap();
        assert!(pack(&packed) > 0);
        let arrived = take_in_packed(&packed, &report).unwrap();
        assert_eq!(arrived.len(), 1);
        assert_eq!(
            std::fs::read_to_string(report.join("failed/macos/kern/output.txt")).unwrap(),
            "kern, first\n"
        );
        // Nothing of the unpacking stays beside the records.
        assert_eq!(files(&report), ["failed"]);
    }

    #[test]
    fn the_prune_takes_the_records_that_no_run_touched_for_long() {
        use std::time::{Duration, SystemTime};
        let root = tempfile::tempdir().unwrap();
        let report = root.path();
        let old = keep(report, &first_run("kern", "old\n", None)).unwrap();
        let new = keep(report, &first_run("editor", "new\n", None)).unwrap();
        let month_ago = SystemTime::now() - Duration::from_secs(30 * 86_400);
        for file in files(&old) {
            let file = std::fs::File::options()
                .write(true)
                .open(old.join(file))
                .unwrap();
            file.set_modified(month_ago).unwrap();
        }
        let before = SystemTime::now() - Duration::from_secs(14 * 86_400);
        assert_eq!(older_than(report, before), [old]);
        assert!(new.is_dir());
        assert!(older_than(&report.join("missing"), before).is_empty());
    }
}
