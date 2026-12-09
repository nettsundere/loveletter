//! What a stage of UI scenarios says and keeps while its scenarios run, so
//! that a run which is stopped still names the scenarios that had not ended.
//!
//! The Linux runner holds a scenario's output back until the scenario ends
//! and then prints it as one block, so that the lines of two scenarios never
//! mix. A scenario that hung had then printed nothing. On 2026-11-27 one
//! test of `command_sheet` hung in the container. The run on the Mac read
//! ten minutes without a line as a container that had died, stopped it, and
//! named neither the scenario nor the test (item 524).
//!
//! So the output is split in time. A scenario says at once that it starts,
//! and once a minute that it still runs and in which test. Its output goes
//! to a file as it comes, and is still printed as one block at the end. The
//! stage keeps these files, the names that were asked for and each result in
//! one folder under the report's folder. The container shares that folder
//! with the Mac. Whatever stops the run, the Mac reads there which names
//! have no result, which test each one ran and what it had printed.
//!
//! The macOS VM and the Windows VM run their scenarios one at a time, with
//! the output as it comes. A scenario that hung there waited until a person
//! noticed and ended the run by hand: three times in the week to
//! 2026-11-28 a Windows scenario stood still for 9 to 17 minutes, and one
//! such end lost the scenario's output and the app's log (item 550). So
//! every run of a scenario, in the container and in the VMs, has one clock:
//! the line a minute and the limit of this file. Where xtask runs the
//! scenarios (the container, the measured runs in the VMs) this code says
//! the lines. The plain runs of the Windows VM (`run-ui.ps1`) and the runs
//! of single tests (`one-test-runs.sh`) say them in the same words, which a
//! test here checks.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, Result};

/// How often a scenario that still runs says so. The run on the Mac stops a
/// container that wrote no line for ten minutes (`SILENT_MINUTES`), and
/// asks after a Windows VM that wrote none for as long (`STALL` in
/// `windows_vm`), so a line a minute also tells it that the run works.
pub const STILL_RUNNING_EVERY: Duration = Duration::from_secs(60);

/// How many of the last lines of a scenario's output the run prints for a
/// scenario that had not ended.
pub const TAIL_LINES: usize = 20;

/// The variable that sets the longest time one UI scenario may run, in
/// seconds, in the Linux container and in the two VMs. It exists for a look
/// at a scenario that hangs: with a short limit the run names the test after
/// two minutes and not after fifteen.
pub const LIMIT_SWITCH: &str = "LOVELETTER_UI_SCENARIO_LIMIT_SECS";

/// The longest that one UI scenario may run, in seconds, on every platform.
///
/// The slowest scenarios, as the runs kept their times: on Linux,
/// `join_letters` took 531 s beside five other scenarios, and on
/// 2026-11-12, at a load of 161 on ten cores, six of its seven tests took
/// 845 s. In the Windows VM, measured and one at a time, `han_even` took
/// 342 s, `auto_kern` 310 s and `kern_follows` 298 s. In the macOS VM,
/// `han_even` took 283 s. So a scenario past this limit has stopped
/// answering, unless a busy Linux machine slowed it down.
///
/// The limit may stand above the ten minutes of silence after which the
/// run on the Mac asks after a container or a VM: a scenario that runs
/// prints a line every minute ([`STILL_RUNNING_EVERY`]), so the run is
/// never silent while the limit counts. [`LIMIT_SWITCH`] sets another
/// limit for one run. `tools/windows-vm/run-ui.ps1` and
/// `tools/one-test-runs.sh` hold the same number, and a test here checks
/// that they do.
pub const LIMIT_SECS: u32 = 900;

/// The limit of this run: [`LIMIT_SECS`], or what [`LIMIT_SWITCH`] sets.
pub fn limit_of_this_run() -> u32 {
    limit_secs(std::env::var(LIMIT_SWITCH).ok().as_deref(), LIMIT_SECS)
}

/// The line that says that this run has a limit of its own. None for the
/// usual limit.
pub fn other_limit_line(limit: u32) -> Option<String> {
    (limit != LIMIT_SECS).then(|| {
        format!("ui: a scenario may run for {limit} s in this run, not {LIMIT_SECS} s ({LIMIT_SWITCH} is set)")
    })
}

/// The first sentence of the note that a run prints after it ended a
/// scenario at the limit: the scenario, how long it ran, the limit, and
/// the test that it was in. The program prints nothing when it is ended,
/// so its output would otherwise stop in the middle of a test with no
/// reason.
pub fn limit_note(name: &str, ran_secs: u64, limit: u32, running: Option<&str>) -> String {
    let running = match running {
        Some(test) => format!("while it ran the test {test}"),
        None => "between two tests".to_owned(),
    };
    format!(
        "ui: the scenario {name} ran for {ran_secs} s and was ended at the limit of {limit} s {running}."
    )
}

/// What stands for the step that failed in a scenario that the limit
/// ended: in the account at the end of a layer and in the record.
pub fn limit_step(limit: u32, running: Option<&str>) -> String {
    match running {
        Some(test) => format!("ended at the limit of {limit} s in the test {test}"),
        None => format!("ended at the limit of {limit} s between two tests"),
    }
}

/// The note's last sentence in a VM, where the scenarios run one at a
/// time: what is kept, and how to run the test that hung alone. `command`
/// is the command that runs the VM's scenarios (`cargo xtask ui-windows`).
pub fn in_a_vm_advice(command: &str, name: &str, running: Option<&str>) -> String {
    let alone = match running {
        Some(test) => format!("{command} {name}::{test}"),
        None => format!("{command} {name}"),
    };
    format!(" Its output so far is kept in its record. To look at it alone: {alone}")
}

/// The variable that names the file of the Windows app's own log. The app
/// has no console, so it writes there what it does at its start and where
/// it fails. A run gives each scenario a file of its own, so that the log
/// of a scenario that failed is that scenario's and no other's.
pub const APP_LOG_SWITCH: &str = "LOVELETTER_UI_LOG";

/// The limit that `set` asks for, or `usual` when it is not a whole number
/// of seconds above zero.
pub fn limit_secs(set: Option<&str>, usual: u32) -> u32 {
    set.and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|seconds| *seconds > 0)
        .unwrap_or(usual)
}

/// The line that a scenario prints when it starts, before any of its output.
pub fn starts_line(name: &str, display: u32, again_alone: bool) -> String {
    let again = if again_alone { " again alone" } else { "" };
    format!("=== ui scenario {name} starts{again} (display :{display})")
}

/// The test that a scenario binary was running, read from what the harness
/// had printed. With one test thread the harness prints `test <name> ... `
/// when a test starts and the result on the same line when it ends. None
/// before the first test and between two tests.
pub fn test_running(output: &str) -> Option<String> {
    let (name, rest) = output
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("test ")?.split_once(" ..."))?;
    let rest = rest.trim_start();
    let ended = ["ok", "FAILED", "ignored"]
        .iter()
        .any(|result| rest.starts_with(result));
    (!ended && !name.is_empty()).then(|| name.to_owned())
}

/// The line that a scenario prints while it still runs: its name, for how
/// long, and the test that it is in.
pub fn still_running_line(name: &str, elapsed: Duration, test: Option<&str>) -> String {
    let minutes = elapsed.as_secs() / 60;
    match test {
        Some(test) => format!("ui: still running: {name}, {minutes} min, in the test {test}"),
        None => format!("ui: still running: {name}, {minutes} min, between two tests"),
    }
}

/// The last `lines` lines of `text` that are not empty.
pub fn tail(text: &str, lines: usize) -> String {
    let kept: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    kept[kept.len().saturating_sub(lines)..].join("\n")
}

/// How one scenario of a stage ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    /// Failed, with the step that failed when the output named one.
    Failed(Option<String>),
    /// Not run, and why.
    NotRun(String),
}

impl Outcome {
    /// The outcome as one line of the stage's file of results.
    fn to_record(&self) -> String {
        let one_line = |text: &str| text.replace(['\n', '\t'], " ");
        match self {
            Outcome::Passed => "passed".to_owned(),
            Outcome::Failed(None) => "failed".to_owned(),
            Outcome::Failed(Some(step)) => format!("failed\t{}", one_line(step)),
            Outcome::NotRun(why) => format!("not run\t{}", one_line(why)),
        }
    }

    fn from_record(record: &str) -> Option<Outcome> {
        let (kind, rest) = match record.split_once('\t') {
            Some((kind, rest)) => (kind, Some(rest)),
            None => (record, None),
        };
        match kind {
            "passed" => Some(Outcome::Passed),
            "failed" => Some(Outcome::Failed(rest.map(str::to_owned))),
            "not run" => Some(Outcome::NotRun(rest.unwrap_or_default().to_owned())),
            _ => None,
        }
    }
}

/// The result of every scenario that a stage was asked for.
#[derive(Debug, PartialEq, Eq)]
pub struct Account {
    /// What the stage prints at its end, one line a scenario or one line
    /// for all that passed.
    pub lines: Vec<String>,
    /// The names that have no result: the stage fails by each of them.
    pub without_a_result: Vec<String>,
}

/// Give every name that was asked for its result line: passed, failed, not
/// run and why, or no result. With `each_passed` a scenario that passed has
/// a line of its own; without it, one line counts them, since a whole layer
/// holds 160 scenarios.
pub fn account(
    asked: &[String],
    results: &BTreeMap<String, Outcome>,
    each_passed: bool,
) -> Account {
    let mut lines = Vec::new();
    let mut without_a_result = Vec::new();
    let mut passed = 0;
    for name in asked {
        match results.get(name) {
            Some(Outcome::Passed) => {
                passed += 1;
                if each_passed {
                    lines.push(format!("ui: {name} passed"));
                }
            }
            Some(Outcome::Failed(Some(step))) => lines.push(format!("ui: {name} failed: {step}")),
            Some(Outcome::Failed(None)) => lines.push(format!("ui: {name} failed")),
            Some(Outcome::NotRun(why)) => lines.push(format!("ui: {name} was not run: {why}")),
            None => {
                lines.push(format!(
                    "ui: {name} has no result: the stage ended before the scenario did"
                ));
                without_a_result.push(name.clone());
            }
        }
    }
    if !each_passed && passed > 0 {
        lines.insert(
            0,
            format!("ui: {passed} of {} scenarios passed", asked.len()),
        );
    }
    Account {
        lines,
        without_a_result,
    }
}

/// A scenario that was asked for and has no result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotEnded {
    pub name: String,
    /// Whether the scenario had started at all.
    pub started: bool,
    /// The test that it was running, when the harness had named one.
    pub test: Option<String>,
    /// The last lines of what it had printed.
    pub tail: String,
}

/// The scenarios that had not ended, in one sentence for the closing
/// message of a run. Empty when every scenario has a result.
pub fn not_ended_in_words(left: &[NotEnded]) -> String {
    if left.is_empty() {
        return String::new();
    }
    let each: Vec<String> = left
        .iter()
        .map(|scenario| match (&scenario.test, scenario.started) {
            (Some(test), _) => format!("{} (in the test {test})", scenario.name),
            (None, true) => format!("{} (between two tests)", scenario.name),
            (None, false) => format!("{} (not started yet)", scenario.name),
        })
        .collect();
    format!(
        " These scenarios had not ended: {}. What each one had printed stands above.",
        each.join(", ")
    )
}

/// What the run prints for one scenario that had not ended: its name and
/// the last lines of its output. None for a scenario that printed nothing.
pub fn not_ended_block(scenario: &NotEnded) -> Option<String> {
    (!scenario.tail.is_empty()).then(|| {
        format!(
            "=== ui scenario {} had not ended; the last lines that it printed ===\n{}",
            scenario.name, scenario.tail
        )
    })
}

/// What the run on the Mac says after it stopped a container that wrote no
/// line for `minutes`. `engine_answered` is whether Docker's engine gave
/// its version when the run last asked: the message blames Docker only when
/// it did not.
pub fn silent_container_message(
    minutes: u64,
    last_line: &str,
    engine_answered: bool,
    left: &[NotEnded],
) -> String {
    let engine = if engine_answered {
        "Docker's engine answered when the run last asked it, so the container itself stopped writing, and Docker is not the first place to look."
    } else {
        "Docker's engine did not answer the last question either: check `docker ps`, restart Docker if it does not answer, and run the gate again."
    };
    format!(
        "the Linux gate container printed nothing for {minutes} minutes and was stopped. Its last line was `{last_line}`. {engine}{}",
        not_ended_in_words(left)
    )
}

/// The folder in which a stage on `platform` keeps its files, under the
/// report's folder.
pub fn stage_dir(report_dir: &Path, platform: &str) -> PathBuf {
    report_dir.join("ui-stage").join(platform)
}

/// The files of one stage: the names that were asked for, each scenario's
/// output as it comes, and each result.
pub struct Stage {
    dir: PathBuf,
    /// Held while a result is added, so that two scenarios that end at once
    /// write whole lines.
    results: Mutex<()>,
}

const ASKED: &str = "asked.txt";
const RESULTS: &str = "results.txt";

impl Stage {
    /// Start a stage in `dir`: the files of the stage before it go, and the
    /// names that this one was asked for are written down.
    pub fn begin(dir: &Path, asked: &[String]) -> Result<Stage> {
        clear(dir)?;
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        std::fs::write(dir.join(ASKED), asked.join("\n"))
            .with_context(|| format!("write the scenarios' names into {}", dir.display()))?;
        Ok(Stage::at(dir))
    }

    /// The stage whose files are in `dir`, to read what it left.
    pub fn at(dir: &Path) -> Stage {
        Stage {
            dir: dir.to_path_buf(),
            results: Mutex::new(()),
        }
    }

    /// Where the test binary of `name` writes its standard output.
    pub fn output_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.out"))
    }

    /// Where the test binary of `name` and its app write their errors.
    pub fn errors_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.err"))
    }

    /// Where the app of `name` writes its own log, when the app writes one
    /// (the Windows app, see [`APP_LOG_SWITCH`]).
    pub fn app_log_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.app.log"))
    }

    /// Write down how `name` ended. A result that cannot be written leaves
    /// the name without one, and the account at the end then names it.
    pub fn keep_result(&self, name: &str, outcome: &Outcome) {
        use std::io::Write;
        let _held = self.results.lock().unwrap_or_else(|p| p.into_inner());
        let line = format!("{name}\t{}\n", outcome.to_record());
        let written = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join(RESULTS))
            .and_then(|mut file| file.write_all(line.as_bytes()));
        if let Err(e) = written {
            eprintln!("ui: the result of {name} was not written down: {e}");
        }
    }

    /// The names that the stage was asked for, in their order.
    pub fn asked(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join(ASKED))
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// The results written down so far. A scenario that ran twice keeps its
    /// last result.
    pub fn results(&self) -> BTreeMap<String, Outcome> {
        std::fs::read_to_string(self.dir.join(RESULTS))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (name, record) = line.split_once('\t')?;
                Some((name.to_owned(), Outcome::from_record(record)?))
            })
            .collect()
    }

    /// The scenarios that were asked for and have no result, each with the
    /// test that it ran and the last lines that it printed.
    pub fn not_ended(&self) -> Vec<NotEnded> {
        let results = self.results();
        self.asked()
            .into_iter()
            .filter(|name| !results.contains_key(name))
            .map(|name| {
                let read = |path: PathBuf| {
                    std::fs::read(path)
                        .ok()
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                };
                let output = read(self.output_path(&name));
                let errors = read(self.errors_path(&name)).unwrap_or_default();
                let printed = output.clone().unwrap_or_default();
                let both = format!("{printed}\n{errors}");
                NotEnded {
                    started: output.is_some(),
                    test: test_running(&printed),
                    tail: tail(&both, TAIL_LINES),
                    name,
                }
            })
            .collect()
    }
}

/// Remove the files of a stage, so that the next run cannot read them as
/// its own.
pub fn clear(dir: &Path) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("remove {}", dir.display())),
    }
}

// Why not the CLI or the UI: no command or window runs xtask, and these
// lines are said by a run in the container or a VM only when a scenario
// hangs or the run is stopped, which no test of the product can bring about.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn names(of: &[&str]) -> Vec<String> {
        of.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn the_limit_is_the_usual_one_unless_a_whole_number_of_seconds_is_set() {
        assert_eq!(limit_secs(None, 900), 900);
        assert_eq!(limit_secs(Some("150"), 900), 150);
        assert_eq!(limit_secs(Some(" 150 "), 900), 150);
        assert_eq!(limit_secs(Some("0"), 900), 900);
        assert_eq!(limit_secs(Some("soon"), 900), 900);
    }

    #[test]
    fn a_scenario_that_the_limit_ended_is_named_with_its_test_in_one_form() {
        assert_eq!(
            limit_note("join_check", 900, 900, Some("the_sheet_walks")),
            "ui: the scenario join_check ran for 900 s and was ended at the limit of 900 s while it ran the test the_sheet_walks."
        );
        assert_eq!(
            limit_note("join_check", 901, 900, None),
            "ui: the scenario join_check ran for 901 s and was ended at the limit of 900 s between two tests."
        );
        assert_eq!(
            limit_step(120, Some("the_sheet_walks")),
            "ended at the limit of 120 s in the test the_sheet_walks"
        );
        assert_eq!(
            in_a_vm_advice(
                "cargo xtask ui-windows",
                "join_check",
                Some("the_sheet_walks")
            ),
            " Its output so far is kept in its record. To look at it alone: cargo xtask ui-windows join_check::the_sheet_walks"
        );
        assert_eq!(other_limit_line(LIMIT_SECS), None);
        assert_eq!(
            other_limit_line(120).as_deref(),
            Some(
                "ui: a scenario may run for 120 s in this run, not 900 s (LOVELETTER_UI_SCENARIO_LIMIT_SECS is set)"
            )
        );
    }

    /// The scripts that run scenarios without xtask say the clock's lines
    /// in the words of this file, with their own variables in place of the
    /// values: `NAME`, `TEST`, `4242` (minutes) and `4343` (seconds that
    /// it ran) are put there, and `LIMIT_SECS` too.
    fn as_the_script_says(line: &str, variables: &[(&str, &str)]) -> String {
        let usual = format!("not {LIMIT_SECS} s");
        let mut said = line.replace(&usual, "not $usual s");
        for (value, variable) in variables {
            said = said.replace(value, variable);
        }
        said
    }

    // The scripts are the plain runs of the VMs and the runs of single
    // tests: when one says it otherwise, a person reads two forms, and a
    // search for one of them misses the other's runs.
    #[test]
    fn the_scripts_keep_the_clocks_number_and_words() {
        let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools");
        let windows = std::fs::read_to_string(tools.join("windows-vm/run-ui.ps1")).unwrap();
        let shell = std::fs::read_to_string(tools.join("one-test-runs.sh")).unwrap();
        assert!(
            windows.contains(&format!("$usual = {LIMIT_SECS}\n")),
            "run-ui.ps1"
        );
        assert!(
            shell.contains(&format!("usual={LIMIT_SECS}\n")),
            "one-test-runs.sh"
        );
        let every = STILL_RUNNING_EVERY.as_secs();
        assert!(windows.contains(&format!("$stillEvery = {every}\n")));
        assert!(shell.contains(&format!("still_every=\"${{still_every:-{every}}}\"\n")));
        for script in [&windows, &shell] {
            assert!(script.contains(LIMIT_SWITCH));
        }
        let minute = Duration::from_secs(4242 * 60);
        let other = other_limit_line(4343).unwrap();
        // The Windows script runs whole files and single tests.
        let ps = [
            ("NAME", "${file}"),
            ("TEST", "${running}"),
            ("4242", "$minutes"),
        ];
        let ps_note = [
            ("NAME", "${file}"),
            ("TEST", "${running}"),
            ("4343", "$took"),
            ("4444", "$limit"),
        ];
        for line in [
            as_the_script_says(&still_running_line("NAME", minute, Some("TEST")), &ps),
            as_the_script_says(&still_running_line("NAME", minute, None), &ps),
            as_the_script_says(&limit_note("NAME", 4343, 4444, Some("TEST")), &ps_note),
            as_the_script_says(&limit_note("NAME", 4343, 4444, None), &ps_note),
            as_the_script_says(&limit_step(4444, Some("TEST")), &ps_note),
            as_the_script_says(&limit_step(4444, None), &ps_note),
            as_the_script_says(
                &in_a_vm_advice("cargo xtask ui-windows", "NAME", Some("TEST")),
                &ps_note,
            ),
            as_the_script_says(
                &in_a_vm_advice("cargo xtask ui-windows", "NAME", None),
                &ps_note,
            ),
            as_the_script_says(&other, &[("4343", "$limit")]),
        ] {
            assert!(windows.contains(&line), "run-ui.ps1 lacks `{line}`");
        }
        // The shell script runs single tests, whose test is known.
        let sh = [("NAME", "$file"), ("TEST", "$test"), ("4242", "$minutes")];
        let sh_note = [
            ("NAME", "$file"),
            ("TEST", "$test"),
            ("4343", "$ran"),
            ("4444", "$limit"),
        ];
        for line in [
            as_the_script_says(&still_running_line("NAME", minute, Some("TEST")), &sh),
            as_the_script_says(&limit_note("NAME", 4343, 4444, Some("TEST")), &sh_note),
            as_the_script_says(&limit_step(4444, Some("TEST")), &sh_note),
            as_the_script_says(&other, &[("4343", "$limit")]),
        ] {
            assert!(shell.contains(&line), "one-test-runs.sh lacks `{line}`");
        }
        // The account at the end of a plain run of whole files.
        for line in [
            "\"ui: ${scenario} passed\"",
            "\"ui: ${scenario} failed: $at\"",
        ] {
            assert!(windows.contains(line), "run-ui.ps1 lacks {line}");
        }
    }

    #[test]
    fn a_scenario_says_that_it_starts_and_on_which_display() {
        assert_eq!(
            starts_line("command_sheet", 101, false),
            "=== ui scenario command_sheet starts (display :101)"
        );
        assert_eq!(
            starts_line("command_sheet", 107, true),
            "=== ui scenario command_sheet starts again alone (display :107)"
        );
    }

    #[test]
    fn the_test_that_runs_is_the_one_whose_line_has_no_result() {
        let hung = "\nrunning 3 tests\n\
            test a_command_runs ... ok <12.031s>\n\
            test a_command_from_the_sheet_is_one_change_that_undo_takes_back ... ";
        assert_eq!(
            test_running(hung).as_deref(),
            Some("a_command_from_the_sheet_is_one_change_that_undo_takes_back")
        );
        // With `--nocapture` the test's own lines follow its name.
        let loud =
            "running 1 test\ntest redraw_shows ... [redraw] step 1: Launch\n[redraw] step 2: Click";
        assert_eq!(test_running(loud).as_deref(), Some("redraw_shows"));
        // Between two tests, after the last one, and before the first.
        assert_eq!(test_running("test a ... ok <1.000s>\n"), None);
        assert_eq!(test_running("test a ... FAILED <1.000s>\n"), None);
        assert_eq!(test_running("test a ... ignored, on Linux only\n"), None);
        assert_eq!(test_running("running 3 tests\n"), None);
        assert_eq!(test_running(""), None);
    }

    #[test]
    fn the_line_of_a_scenario_that_still_runs_names_it_its_minutes_and_its_test() {
        assert_eq!(
            still_running_line(
                "command_sheet",
                Duration::from_secs(245),
                Some("a_command_from_the_sheet_is_one_change_that_undo_takes_back")
            ),
            "ui: still running: command_sheet, 4 min, in the test a_command_from_the_sheet_is_one_change_that_undo_takes_back"
        );
        assert_eq!(
            still_running_line("redraw", Duration::from_secs(60), None),
            "ui: still running: redraw, 1 min, between two tests"
        );
    }

    #[test]
    fn every_name_asked_for_has_a_result_line_and_one_without_fails_by_name() {
        let asked = names(&["command_sheet", "redraw", "shortcuts", "settings"]);
        let results = BTreeMap::from([
            ("redraw".to_owned(), Outcome::Passed),
            (
                "shortcuts".to_owned(),
                Outcome::Failed(Some("[shortcuts] step 3: Click: not found".to_owned())),
            ),
            (
                "settings".to_owned(),
                Outcome::NotRun("the disk ran low".to_owned()),
            ),
        ]);
        let named = account(&asked, &results, true);
        assert_eq!(
            named.lines,
            [
                "ui: command_sheet has no result: the stage ended before the scenario did",
                "ui: redraw passed",
                "ui: shortcuts failed: [shortcuts] step 3: Click: not found",
                "ui: settings was not run: the disk ran low",
            ]
        );
        assert_eq!(named.without_a_result, ["command_sheet"]);
        // A whole layer counts the scenarios that passed in one line.
        let whole = account(&asked, &results, false);
        assert_eq!(whole.lines[0], "ui: 1 of 4 scenarios passed");
        assert_eq!(whole.lines.len(), 4);
        assert_eq!(whole.without_a_result, ["command_sheet"]);
        // Every scenario passed: nothing is left without a result.
        let all = BTreeMap::from([("redraw".to_owned(), Outcome::Passed)]);
        let passed = account(&names(&["redraw"]), &all, true);
        assert_eq!(passed.lines, ["ui: redraw passed"]);
        assert!(passed.without_a_result.is_empty());
    }

    #[test]
    fn a_stopped_stage_names_what_had_not_ended_with_its_test_and_its_last_lines() {
        let dir = tempfile::tempdir().unwrap();
        let folder = stage_dir(dir.path(), "linux");
        let asked = names(&["command_sheet", "redraw", "shortcuts", "settings"]);
        let stage = Stage::begin(&folder, &asked).unwrap();
        std::fs::write(
            stage.output_path("command_sheet"),
            "running 3 tests\ntest first ... ok <12.0s>\ntest second_hangs ... ",
        )
        .unwrap();
        std::fs::write(
            stage.errors_path("command_sheet"),
            "[command_sheet] step 4: AwaitWork\n",
        )
        .unwrap();
        std::fs::write(stage.output_path("shortcuts"), "running 2 tests\n").unwrap();
        stage.keep_result("redraw", &Outcome::Failed(Some("a\tstep".to_owned())));
        stage.keep_result("redraw", &Outcome::Passed);

        // The Mac reads the same folder after the container is gone.
        let read = Stage::at(&folder);
        assert_eq!(read.asked(), asked);
        assert_eq!(
            read.results(),
            BTreeMap::from([("redraw".to_owned(), Outcome::Passed)])
        );
        let left = read.not_ended();
        assert_eq!(
            left.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["command_sheet", "shortcuts", "settings"]
        );
        assert_eq!(left[0].test.as_deref(), Some("second_hangs"));
        assert_eq!(
            left[0].tail,
            "running 3 tests\ntest first ... ok <12.0s>\ntest second_hangs ... \n[command_sheet] step 4: AwaitWork"
        );
        assert_eq!(
            not_ended_block(&left[0]).unwrap().lines().next(),
            Some("=== ui scenario command_sheet had not ended; the last lines that it printed ===")
        );
        assert_eq!(not_ended_block(&left[2]), None);
        assert_eq!(
            not_ended_in_words(&left),
            " These scenarios had not ended: command_sheet (in the test second_hangs), shortcuts (between two tests), settings (not started yet). What each one had printed stands above."
        );
        assert_eq!(not_ended_in_words(&[]), "");

        // The next stage starts from nothing.
        let next = Stage::begin(&folder, &names(&["redraw"])).unwrap();
        assert!(next.results().is_empty());
        assert!(!next.output_path("command_sheet").exists());
    }

    #[test]
    fn a_result_survives_its_file_whatever_the_step_holds() {
        for outcome in [
            Outcome::Passed,
            Outcome::Failed(None),
            Outcome::Failed(Some("[a] step 1: Click(\"x\")".to_owned())),
            Outcome::NotRun("no binary was built for scenario a".to_owned()),
        ] {
            assert_eq!(
                Outcome::from_record(&outcome.to_record()),
                Some(outcome.clone())
            );
        }
        assert_eq!(Outcome::from_record("half a li"), None);
    }

    #[test]
    fn the_tail_keeps_the_last_lines_that_are_not_empty() {
        assert_eq!(tail("a\n\nb\nc\n", 2), "b\nc");
        assert_eq!(tail("a\n", 5), "a");
        assert_eq!(tail("", 5), "");
    }

    #[test]
    fn a_silent_container_is_blamed_on_docker_only_when_the_engine_did_not_answer() {
        let left = [NotEnded {
            name: "command_sheet".to_owned(),
            started: true,
            test: Some("second_hangs".to_owned()),
            tail: String::new(),
        }];
        let answered = silent_container_message(10, "test a ... ok", true, &left);
        assert!(
            answered.starts_with(
                "the Linux gate container printed nothing for 10 minutes and was stopped. Its last line was `test a ... ok`. Docker's engine answered when the run last asked it"
            ),
            "{answered}"
        );
        assert!(!answered.contains("restart Docker"), "{answered}");
        assert!(
            answered.ends_with(
                "These scenarios had not ended: command_sheet (in the test second_hangs). What each one had printed stands above."
            ),
            "{answered}"
        );
        let lost = silent_container_message(10, "", false, &[]);
        assert!(lost.contains("restart Docker"), "{lost}");
        assert!(!lost.contains("had not ended"), "{lost}");
    }
}
