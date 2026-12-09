//! The names that `cargo xtask linux`, `ui-macos` and `ui-windows` take: a
//! blackbox UI scenario is a file in `tests/ui-blackbox/tests`, and its name
//! is the file's name without `.rs`. A person often types the name of a test
//! function instead, so the refusal names the file that holds that test, and
//! the form that runs the one test alone (see `one_test`).

use std::path::Path;

use anyhow::{Result, bail};

/// The folder of the scenario files, from the workspace's root.
pub const FOLDER: &str = "tests/ui-blackbox/tests";

/// Refuse the first of `names` that is not a scenario file under `root`.
/// `command` is the command that the person ran (`cargo xtask linux`), and
/// `example` is a scenario that the command can run.
pub fn check(root: &Path, command: &str, example: &str, names: &[String]) -> Result<()> {
    for name in names {
        if !is_a_scenario(root, name) {
            bail!("{}", refusal(root, command, example, name));
        }
    }
    Ok(())
}

/// Whether `name` is a scenario file under `root`.
pub fn is_a_scenario(root: &Path, name: &str) -> bool {
    is_a_plain_name(name) && root.join(FOLDER).join(format!("{name}.rs")).is_file()
}

/// Letters, digits and underscores only: the name becomes part of a path and
/// of a command line in a VM.
fn is_a_plain_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Why `name` was refused. When a scenario file holds a test of that name,
/// the message names the file and the command that runs it.
pub fn refusal(root: &Path, command: &str, example: &str, name: &str) -> String {
    match is_a_plain_name(name)
        .then(|| scenario_with_the_test(root, name))
        .flatten()
    {
        Some(scenario) => {
            // The name may be the one that the test gives its run of the
            // app; only a test function runs alone.
            let alone = if crate::one_test::tests_of(root, &scenario)
                .iter()
                .any(|test| test == name)
            {
                format!(
                    ", or `{command} {scenario}::{name}` for this test alone, which measures nothing"
                )
            } else {
                String::new()
            };
            format!(
                "`{name}` is a test in {FOLDER}/{scenario}.rs, not a scenario. A scenario is a file there: run `{command} {scenario}` for the whole file{alone}"
            )
        }
        None => format!(
            "`{name}` is not a scenario: there is no {FOLDER}/{name}.rs. Scenarios are the names of the files there, such as `{example}`"
        ),
    }
}

/// The scenario file that holds a test called `name`, if one does: a test
/// function (`fn name(`), or the name that a test gives its run of the app
/// (`name: "name"`, which the failure of a run prints). The files are read in
/// the order of their names, so the answer does not change between runs.
fn scenario_with_the_test(root: &Path, name: &str) -> Option<String> {
    let mut files: Vec<_> = std::fs::read_dir(root.join(FOLDER))
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "rs"))
        .collect();
    files.sort();
    let function = format!("fn {name}(");
    let run = format!("name: \"{name}\"");
    files.into_iter().find_map(|path| {
        let text = std::fs::read_to_string(&path).ok()?;
        text.lines()
            .map(str::trim_start)
            .any(|line| line.starts_with(&function) || line.starts_with(&run))
            .then(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .flatten()
    })
}

// Why not the CLI or the UI: no command or window runs xtask. Through
// `cargo xtask linux` the refusal would need Docker, and through `ui-macos`
// or `ui-windows` a VM, to be asked for one name.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(FOLDER);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("metrics.rs"),
            "#[test]\nfn metrics_remap() {}\n\n#[test]\nfn metrics_sheet() {}\n",
        )
        .unwrap();
        std::fs::write(
            folder.join("kern.rs"),
            "#[test]\nfn kern_a_pair() {\n    let scenario = Scenario {\n        name: \"kern_pair\",\n    };\n}\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn a_scenario_file_passes() {
        let dir = tree();
        let names = ["metrics".to_owned(), "kern".to_owned()];
        check(dir.path(), "cargo xtask linux", "launch_and_quit", &names).unwrap();
    }

    #[test]
    fn the_name_of_a_test_is_refused_with_its_file_and_the_command() {
        let dir = tree();
        let names = ["metrics_remap".to_owned()];
        let refused = check(dir.path(), "cargo xtask linux", "launch_and_quit", &names)
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("`metrics_remap` is a test in"),
            "{refused}"
        );
        assert!(refused.contains("metrics.rs"), "{refused}");
        assert!(refused.contains("`cargo xtask linux metrics`"), "{refused}");
        assert!(
            refused.contains("`cargo xtask linux metrics::metrics_remap` for this test alone"),
            "{refused}"
        );
    }

    #[test]
    fn the_name_that_a_test_gives_its_run_is_refused_with_its_file() {
        let dir = tree();
        let refused = refusal(
            dir.path(),
            "cargo xtask ui-macos",
            "launch_and_quit",
            "kern_pair",
        );
        assert!(refused.contains("kern.rs"), "{refused}");
        assert!(refused.contains("`cargo xtask ui-macos kern`"), "{refused}");
        // `kern_pair` is the name of a run, not of a test function.
        assert!(!refused.contains("kern::kern_pair"), "{refused}");
    }

    #[test]
    fn a_name_that_nothing_holds_is_refused_with_an_example() {
        let dir = tree();
        let refused = refusal(
            dir.path(),
            "cargo xtask ui-windows",
            "windows_driver",
            "metric",
        );
        assert!(refused.contains("`metric` is not a scenario"), "{refused}");
        assert!(refused.contains("`windows_driver`"), "{refused}");
    }

    #[test]
    fn a_name_that_is_not_plain_is_refused_and_never_read_as_a_path() {
        let dir = tree();
        let names = ["../tests/metrics".to_owned()];
        assert!(
            check(
                dir.path(),
                "cargo xtask ui-macos",
                "launch_and_quit",
                &names
            )
            .is_err()
        );
    }
}
