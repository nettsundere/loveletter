//! One test of a blackbox UI scenario, run alone: `cargo xtask linux
//! history::history_is_cut_to_the_days_from_since_to_until`, and the same
//! form for `ui-macos`, `ui-windows` and `ui-all`.
//!
//! A whole-file run is a gate: it builds the instrumented programs, counts
//! the coverage, runs a failed scenario a second time and assembles the
//! report. A person in the middle of a fault wants none of that. On
//! 2026-11-27 one test took nine runs of `cargo xtask linux history`, 7 to 9
//! minutes each, of which the tests took under a minute (item 538).
//!
//! So a name of the form `<file>::<test>` asks for another kind of run: the
//! plain build, the one test, its output as it comes, and nothing around
//! it. This module reads such names, refuses the ones that cannot run before
//! a container or a VM starts, and holds the lines that the three runs say
//! in the same words.

use std::path::Path;

use anyhow::{Result, bail};

use crate::scenario_names;

/// One test of one scenario file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneTest {
    /// The scenario file, without `.rs`.
    pub file: String,
    /// The test function in that file.
    pub test: String,
}

impl OneTest {
    /// The test as a person types it: `<file>::<test>`.
    pub fn name(&self) -> String {
        format!("{}::{}", self.file, self.test)
    }
}

/// The command line that a run was asked with, for the refusals and the
/// first line.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    /// The command that the person ran (`cargo xtask linux`).
    pub command: &'a str,
    /// A scenario file that the command can run, for a refusal's example.
    pub example: &'a str,
    /// The names that the person gave.
    pub names: &'a [String],
    /// `--times`, when the person gave it.
    pub times: Option<u32>,
}

/// Read the names of a command line. `Some` holds the tests of a run of
/// single tests, and `None` means that every name is a whole scenario file.
/// A name that cannot run is refused here, with what to type instead:
///
/// - a file that is not a scenario;
/// - a test that its file does not hold, with the tests that it holds;
/// - single tests and whole files on one command line;
/// - `--times` without a single test.
pub fn read(root: &Path, asked: &Asked<'_>) -> Result<Option<Vec<OneTest>>> {
    let Asked {
        command,
        example,
        names,
        times,
    } = *asked;
    let (single, whole): (Vec<&String>, Vec<&String>) =
        names.iter().partition(|name| name.contains("::"));
    if single.is_empty() {
        if let Some(times) = times {
            bail!("{}", times_needs_a_test(root, command, &whole, times));
        }
        scenario_names::check(root, command, example, names)?;
        return Ok(None);
    }
    if let (Some(test), Some(file)) = (single.first(), whole.first()) {
        bail!(
            "`{test}` names one test and `{file}` names a whole file. A run of one test measures nothing, and a run of a whole file is measured, so one command line takes only one kind. Run `{command} {test}` and `{command} {file}` one after the other"
        );
    }
    let mut tests = Vec::new();
    for name in single {
        let (file, test) = name.split_once("::").unwrap_or((name.as_str(), ""));
        if !scenario_names::is_a_scenario(root, file) {
            bail!("{}", scenario_names::refusal(root, command, example, file));
        }
        let held = tests_of(root, file);
        if !held.iter().any(|t| t == test) {
            bail!("{}", unknown_test(command, file, test, &held));
        }
        tests.push(OneTest {
            file: file.to_owned(),
            test: test.to_owned(),
        });
    }
    Ok(Some(tests))
}

/// Why `--times` was refused for whole files, with the tests of the first
/// file that was named, when it is a scenario.
fn times_needs_a_test(root: &Path, command: &str, files: &[&String], times: u32) -> String {
    let mut refusal = format!(
        "--times runs one test several times in a row, so it needs the name of a test: `{command} <file>::<test> --times {times}`"
    );
    if let Some(file) = files
        .first()
        .filter(|file| scenario_names::is_a_scenario(root, file))
    {
        refusal.push_str(&format!(
            ". The tests of {file} are: {}",
            tests_of(root, file).join(", ")
        ));
    }
    refusal
}

/// Why a test's name was refused: the file does not hold it. The message
/// lists the tests that the file holds, each as the person would type it.
fn unknown_test(command: &str, file: &str, test: &str, held: &[String]) -> String {
    let folder = scenario_names::FOLDER;
    if held.is_empty() {
        return format!("`{file}::{test}` names no test: {folder}/{file}.rs holds no test at all");
    }
    let listed: Vec<String> = held
        .iter()
        .map(|test| format!("  {command} {file}::{test}"))
        .collect();
    format!(
        "`{file}::{test}` names no test: {folder}/{file}.rs holds no test called `{test}`. Its tests are:\n{}",
        listed.join("\n")
    )
}

/// The tests that the scenario file `file` holds, in the order of the file.
pub fn tests_of(root: &Path, file: &str) -> Vec<String> {
    let path = root.join(scenario_names::FOLDER).join(format!("{file}.rs"));
    std::fs::read_to_string(path)
        .map(|text| test_names(&text))
        .unwrap_or_default()
}

/// The names of the test functions in the text of a scenario file: each
/// `fn` that follows a `#[test]` line, with other attributes allowed in
/// between (`#[ignore]`, a `#[cfg(…)]`).
fn test_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut after_test = false;
    for line in text.lines().map(str::trim) {
        if line == "#[test]" {
            after_test = true;
        } else if after_test && !line.starts_with("#[") && !line.starts_with("//") {
            let name: String = line
                .strip_prefix("fn ")
                .unwrap_or_default()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                names.push(name);
            }
            after_test = false;
        }
    }
    names
}

/// The files of `tests`, each once, in the order in which they were named.
pub fn files(tests: &[OneTest]) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for test in tests {
        if !files.contains(&test.file) {
            files.push(test.file.clone());
        }
    }
    files
}

/// The first line of a run of single tests. `tag` starts the line as the
/// run's other lines start (`linux`, `ui-macos`), and `command` is the
/// command that runs whole files for a gate (`cargo xtask linux`).
pub fn first_line(tag: &str, command: &str, tests: &[OneTest], times: u32) -> String {
    let what = match tests {
        [one] => format!("the test {}", one.name()),
        many => format!("{} tests", many.len()),
    };
    let alone = if tests.len() == 1 {
        "alone"
    } else {
        "one after another"
    };
    let repeated = if times > 1 {
        format!(", {times} times in a row until a run fails")
    } else {
        String::new()
    };
    format!(
        "{tag}: this run measures nothing and proves nothing for a gate. It runs {what} {alone}{repeated}, with the plain build: no coverage, no report, no second run. For a gate, run the whole file: `{command} {}`",
        files(tests).join(" ")
    )
}

/// What the script of a run takes after its own name: how many times to
/// run, then each test as `<file>::<test>`. The scripts are
/// `tools/linux/run-one-test.sh`, `tools/macos-vm/run-one-test.sh` and, on
/// Windows, `tools/windows-vm/run-ui.ps1` with `-Times`.
pub fn script_arguments(tests: &[OneTest], times: u32) -> Vec<String> {
    let mut arguments = vec![times.to_string()];
    arguments.extend(tests.iter().map(OneTest::name));
    arguments
}

/// The parts of a run and how long each took, for the line at the run's
/// end: `linux: 48 s: 2 s for the copy of the tree, 31 s in the container`.
/// A part of less than half a second is left out.
pub fn parts_line(tag: &str, parts: &[(&str, std::time::Duration)]) -> String {
    let whole: f64 = parts.iter().map(|(_, took)| took.as_secs_f64()).sum();
    let named: Vec<String> = parts
        .iter()
        .filter(|(_, took)| took.as_secs_f64() >= 0.5)
        .map(|(what, took)| format!("{:.0} s {what}", took.as_secs_f64()))
        .collect();
    format!("{tag}: {whole:.0} s: {}", named.join(", "))
}

// Why not the CLI or the UI: no command or window runs xtask. Through
// `cargo xtask linux` a refusal would need Docker, and through `ui-macos`
// or `ui-windows` a VM, to be asked for one name.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(scenario_names::FOLDER);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("history.rs"),
            "fn open_history() -> Vec<Step> {\n    vec![]\n}\n\n#[test]\nfn history_lists_changes() {}\n\n#[test]\n#[ignore]\n// Needs a day of its own.\nfn history_dates() {\n    let scenario = Scenario {\n        name: \"history_cut\",\n    };\n}\n",
        )
        .unwrap();
        std::fs::write(folder.join("redraw.rs"), "#[test]\nfn redraw_all() {}\n").unwrap();
        std::fs::write(folder.join("empty.rs"), "fn helper() {}\n").unwrap();
        dir
    }

    fn asked<'a>(names: &'a [String], times: Option<u32>) -> Asked<'a> {
        Asked {
            command: "cargo xtask linux",
            example: "launch_and_quit",
            names,
            times,
        }
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_file_and_a_test_are_read_from_one_name() {
        let dir = tree();
        let names = names(&["history::history_dates"]);
        let tests = read(dir.path(), &asked(&names, None)).unwrap().unwrap();
        assert_eq!(
            tests,
            [OneTest {
                file: "history".to_owned(),
                test: "history_dates".to_owned()
            }]
        );
        assert_eq!(tests[0].name(), "history::history_dates");
    }

    #[test]
    fn whole_files_are_no_run_of_single_tests() {
        let dir = tree();
        let names = names(&["history", "redraw"]);
        assert_eq!(read(dir.path(), &asked(&names, None)).unwrap(), None);
        assert_eq!(read(dir.path(), &asked(&[], None)).unwrap(), None);
    }

    #[test]
    fn several_tests_are_taken_in_the_order_given() {
        let dir = tree();
        let names = names(&[
            "redraw::redraw_all",
            "history::history_dates",
            "history::history_lists_changes",
        ]);
        let tests = read(dir.path(), &asked(&names, Some(2))).unwrap().unwrap();
        assert_eq!(tests.len(), 3);
        assert_eq!(files(&tests), ["redraw", "history"]);
        assert_eq!(
            script_arguments(&tests, 2),
            [
                "2",
                "redraw::redraw_all",
                "history::history_dates",
                "history::history_lists_changes"
            ]
        );
    }

    #[test]
    fn a_test_that_the_file_does_not_hold_is_refused_with_the_files_tests() {
        let dir = tree();
        // A helper function and the name that a test gives its run of the
        // app are not tests.
        for unknown in ["history_date", "open_history", "history_cut", ""] {
            let names = names(&[&format!("history::{unknown}")]);
            let refused = read(dir.path(), &asked(&names, None))
                .unwrap_err()
                .to_string();
            assert!(refused.contains("names no test"), "{refused}");
            assert!(refused.contains("history.rs"), "{refused}");
            assert!(
                refused.contains("  cargo xtask linux history::history_lists_changes\n"),
                "{refused}"
            );
            assert!(
                refused.ends_with("  cargo xtask linux history::history_dates"),
                "{refused}"
            );
        }
    }

    #[test]
    fn a_file_without_tests_says_so() {
        let dir = tree();
        let names = names(&["empty::helper"]);
        let refused = read(dir.path(), &asked(&names, None))
            .unwrap_err()
            .to_string();
        assert!(refused.contains("holds no test at all"), "{refused}");
    }

    #[test]
    fn a_file_that_is_not_a_scenario_is_refused_as_a_whole_file_is() {
        let dir = tree();
        let unknown = names(&["histori::history_dates"]);
        let refused = read(dir.path(), &asked(&unknown, None))
            .unwrap_err()
            .to_string();
        assert!(refused.contains("`histori` is not a scenario"), "{refused}");
        // A test's name in the place of the file: the refusal names the file.
        let test_first = names(&["history_dates::history"]);
        let refused = read(dir.path(), &asked(&test_first, None))
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("`history_dates` is a test in"),
            "{refused}"
        );
        let path = names(&["../tests/history::history_dates"]);
        assert!(read(dir.path(), &asked(&path, None)).is_err());
    }

    #[test]
    fn single_tests_and_whole_files_do_not_mix() {
        let dir = tree();
        let names = names(&["redraw", "history::history_dates"]);
        let refused = read(dir.path(), &asked(&names, None))
            .unwrap_err()
            .to_string();
        assert!(refused.contains("only one kind"), "{refused}");
        assert!(
            refused.contains("`cargo xtask linux history::history_dates`"),
            "{refused}"
        );
        assert!(refused.contains("`cargo xtask linux redraw`"), "{refused}");
    }

    #[test]
    fn times_needs_the_name_of_a_test() {
        let dir = tree();
        let names = names(&["history"]);
        let refused = read(dir.path(), &asked(&names, Some(3)))
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("`cargo xtask linux <file>::<test> --times 3`"),
            "{refused}"
        );
        assert!(
            refused.contains("The tests of history are: history_lists_changes, history_dates"),
            "{refused}"
        );
        let refused = read(dir.path(), &asked(&[], Some(3)))
            .unwrap_err()
            .to_string();
        assert!(refused.contains("--times runs one test"), "{refused}");
        assert!(!refused.contains("The tests of"), "{refused}");
    }

    #[test]
    fn the_first_line_says_what_the_run_is_not_and_names_the_whole_file() {
        let one = [OneTest {
            file: "history".to_owned(),
            test: "history_dates".to_owned(),
        }];
        let line = first_line("linux", "cargo xtask linux", &one, 1);
        assert!(
            line.starts_with("linux: this run measures nothing and proves nothing for a gate."),
            "{line}"
        );
        assert!(
            line.contains("the test history::history_dates alone, with the plain build"),
            "{line}"
        );
        assert!(line.ends_with("`cargo xtask linux history`"), "{line}");
        let two = [
            one[0].clone(),
            OneTest {
                file: "redraw".to_owned(),
                test: "redraw_all".to_owned(),
            },
            OneTest {
                file: "history".to_owned(),
                test: "history_lists_changes".to_owned(),
            },
        ];
        let line = first_line("ui-all", "cargo xtask ui-all", &two, 3);
        assert!(
            line.contains("3 tests one after another, 3 times in a row until a run fails,"),
            "{line}"
        );
        assert!(
            line.ends_with("`cargo xtask ui-all history redraw`"),
            "{line}"
        );
    }

    /// Run `tools/one-test-runs.sh` under bash with a test that only
    /// prints: its run number `fail_at` fails, and `harness` is the line
    /// that the harness would print first. Returns whether the runs
    /// passed, what they printed, and the folder of the records.
    #[cfg(unix)]
    fn runs(arguments: &[&str], fail_at: u32, harness: &str) -> (bool, String, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let script =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/one-test-runs.sh");
        let body = r#". "$SCRIPT"
platform=linux
report="$REPORT"
run_test() {
  n=$(cat "$REPORT/count" 2>/dev/null || echo 0)
  n=$((n + 1))
  echo "$n" >"$REPORT/count"
  echo "$HARNESS"
  echo "the app wrote this to its standard error" >&2
  if [ "$n" -eq "$FAIL_AT" ]; then
    echo "[$1] step 3: Click(\"ok\"): not found after 60s" >&2
    return 101
  fi
}
one_test_runs "$@"
"#;
        let out = std::process::Command::new("bash")
            .args(["-c", body, "bash"])
            .args(arguments)
            .env("SCRIPT", script)
            .env("REPORT", dir.path())
            .env("FAIL_AT", fail_at.to_string())
            .env("HARNESS", harness)
            .output()
            .unwrap();
        let printed = String::from_utf8_lossy(&out.stdout).into_owned();
        (out.status.success(), printed, dir)
    }

    #[cfg(unix)]
    #[test]
    fn one_run_prints_the_tests_output_and_how_it_ended() {
        let (passed, printed, dir) = runs(&["1", "history::dates"], 0, "running 1 test");
        assert!(passed, "{printed}");
        // Both streams of the test are in the output.
        assert!(printed.contains("running 1 test\n"), "{printed}");
        assert!(
            printed.contains("the app wrote this to its standard error"),
            "{printed}"
        );
        assert!(
            printed.contains("--- history::dates passed in "),
            "{printed}"
        );
        assert!(!printed.contains("--- run 1 of 1"), "{printed}");
        assert!(!dir.path().join("failed").exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_runs_stop_at_the_first_that_fails_and_keep_its_record() {
        let (passed, printed, dir) = runs(&["3", "history::dates"], 2, "running 1 test");
        assert!(!passed, "{printed}");
        assert!(
            printed.contains("--- run 1 of 3: history::dates"),
            "{printed}"
        );
        assert!(
            printed.contains("--- run 2 of 3: history::dates"),
            "{printed}"
        );
        assert!(!printed.contains("--- run 3 of 3"), "{printed}");
        assert!(
            printed.contains("--- history::dates failed in run 2 of 3, after "),
            "{printed}"
        );
        assert!(
            printed.contains(
                "ui: the run of history that failed is kept in target/coverage/failed/linux/history/"
            ),
            "{printed}"
        );
        let record = dir.path().join("failed/linux/history");
        let output = std::fs::read_to_string(record.join("output.txt")).unwrap();
        assert!(output.contains("[history] step 3: Click"), "{output}");
        let about = std::fs::read_to_string(record.join("about.txt")).unwrap();
        assert!(about.contains("scenario: history\n"), "{about}");
        assert!(about.contains("at: [history] step 3: Click"), "{about}");
        assert!(
            about.contains("test: dates, run alone (run 2 of 3)"),
            "{about}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn runs_that_all_pass_say_so_once_and_a_failure_replaces_an_older_record() {
        let (passed, printed, dir) =
            runs(&["2", "history::dates", "redraw::all"], 0, "running 1 test");
        assert!(passed, "{printed}");
        assert!(printed.contains("--- run 2 of 2: redraw::all"), "{printed}");
        assert!(
            printed.ends_with("--- 2 runs in a row passed: history::dates redraw::all\n"),
            "{printed}"
        );
        assert!(!dir.path().join("failed").exists());
        // A single run that fails says so without a run's number.
        let (passed, printed, dir) = runs(&["1", "history::dates"], 1, "running 1 test");
        assert!(!passed, "{printed}");
        assert!(
            printed.contains("--- history::dates failed after "),
            "{printed}"
        );
        assert!(dir.path().join("failed/linux/history/about.txt").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_ran_no_test_fails_the_run() {
        let (passed, printed, dir) = runs(&["3", "history::dates"], 0, "running 0 tests");
        assert!(!passed, "{printed}");
        assert!(
            printed.contains("--- history::dates ran no test"),
            "{printed}"
        );
        assert!(!printed.contains("--- run 2 of 3"), "{printed}");
        assert!(!dir.path().join("failed").exists());
    }

    // A test that hangs is ended at the limit with what it started, names
    // itself once a second here (once a minute in a run), and keeps its
    // record with the limit as its step.
    #[cfg(unix)]
    #[test]
    fn a_test_that_hangs_is_ended_at_the_limit_and_keeps_its_record() {
        let dir = tempfile::tempdir().unwrap();
        let script =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/one-test-runs.sh");
        let body = r#"still_every=1
. "$SCRIPT"
platform=macos
report="$REPORT"
run_test() {
  echo "running 1 test"
  printf 'test %s ... ' "$2"
  sleep 600 &
  echo $! >"$REPORT/sleeper"
  wait
}
one_test_runs "$@"
"#;
        let started = std::time::Instant::now();
        let out = std::process::Command::new("bash")
            .args(["-c", body, "bash", "1", "history::dates_hang"])
            .env("SCRIPT", script)
            .env("REPORT", dir.path())
            .env("LOVELETTER_UI_SCENARIO_LIMIT_SECS", "3")
            .output()
            .unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        let printed = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(!out.status.success(), "{printed}");
        assert!(
            printed.starts_with(
                "ui: a scenario may run for 3 s in this run, not 900 s (LOVELETTER_UI_SCENARIO_LIMIT_SECS is set)\n"
            ),
            "{printed}"
        );
        assert!(
            printed.contains("ui: still running: history, 0 min, in the test dates_hang\n"),
            "{printed}"
        );
        assert!(
            printed.contains("ui: the scenario history ran for 3 s and was ended at the limit of 3 s while it ran the test dates_hang.\n"),
            "{printed}"
        );
        assert!(
            printed.contains("--- history::dates_hang failed after 3 s"),
            "{printed}"
        );
        // The process that the test started went with it.
        let sleeper = std::fs::read_to_string(dir.path().join("sleeper")).unwrap();
        let alive = std::process::Command::new("kill")
            .args(["-0", sleeper.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(!alive.success(), "the test's sleeper {sleeper} still runs");
        let about =
            std::fs::read_to_string(dir.path().join("failed/macos/history/about.txt")).unwrap();
        assert!(
            about.contains("at: ended at the limit of 3 s in the test dates_hang\n"),
            "{about}"
        );
        let output =
            std::fs::read_to_string(dir.path().join("failed/macos/history/output.txt")).unwrap();
        assert!(output.contains("test dates_hang ... "), "{output}");
    }

    /// The Windows script says how single tests ended in the words of the
    /// shell script, so that a person reads one form on the three
    /// platforms.
    #[test]
    fn the_windows_script_ends_single_tests_in_the_same_words() {
        let tools = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools");
        let shell = std::fs::read_to_string(tools.join("one-test-runs.sh")).unwrap();
        let windows = std::fs::read_to_string(tools.join("windows-vm/run-ui.ps1")).unwrap();
        for words in [
            " failed in run ",
            "; the runs stopped there",
            " runs in a row passed: ",
            " ran no test: the program of ",
            ", run alone (run ",
            " passed in ",
            "--exact --test-threads=1 --nocapture",
        ] {
            assert!(windows.contains(words), "run-ui.ps1 lacks `{words}`");
        }
        for words in [
            " failed in run ",
            "; the runs stopped there",
            " runs in a row passed: ",
            " ran no test: the program of ",
            ", run alone (run ",
            " passed in ",
        ] {
            assert!(shell.contains(words), "one-test-runs.sh lacks `{words}`");
        }
        // Both shell runs give the harness the flags that the Windows run gives.
        for script in ["linux/run-one-test.sh", "macos-vm/run-one-test.sh"] {
            let text = std::fs::read_to_string(tools.join(script)).unwrap();
            assert!(
                text.contains("--exact --test-threads=1 --nocapture"),
                "{script}"
            );
        }
    }

    #[test]
    fn the_closing_line_names_each_part_that_took_time() {
        let secs = std::time::Duration::from_secs_f64;
        let line = parts_line(
            "linux",
            &[
                ("for the copy of the tree", secs(2.2)),
                ("for the image", secs(0.2)),
                ("in the container", secs(31.4)),
            ],
        );
        assert_eq!(
            line,
            "linux: 34 s: 2 s for the copy of the tree, 31 s in the container"
        );
    }
}
