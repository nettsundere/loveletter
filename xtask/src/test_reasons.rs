//! The check that every test below the CLI and the UI says why it is there.
//!
//! AGENTS.md asks each unit test module and each crate integration test file
//! to say why the CLI and the UI could not own its tests. The CLI e2e tests
//! and the blackbox UI tests are those surfaces themselves, so they need no
//! reason. The reason is one comment line of a single form ([`REASON`]),
//! right above the module or at the top of the module or the file.
//!
//! `cargo xtask test` runs this check before the tests, and a plain test
//! below runs it in `cargo test` too.

use std::path::Path;

use anyhow::{Context, Result};

use crate::test_code;

/// The start of the comment line that gives the reason.
pub const REASON: &str = "// Why not the CLI or the UI:";

/// The start of a reason that admits the CLI could own the tests, and says
/// what is still missing there.
pub const MOVES_UP: &str = "moves up to the CLI";

/// How many places may wait to move up to the CLI. The count only falls:
/// a place that waits more is refused, and a place that moved up lowers
/// this number in the same change (AGENTS.md, section 5's ceilings).
pub const MOVES_UP_CEILING: usize = 25;

/// The CLI e2e tests, which are a surface of their own and need no reason.
const CLI_E2E: &str = "crates/loveletter-cli/tests/cli";

/// One test module or test file, by its path relative to the workspace and
/// the line where it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub line: usize,
    /// The module's name, or `None` for a whole test file.
    pub module: Option<String>,
}

impl Place {
    fn describe(&self) -> String {
        match &self.module {
            Some(name) => format!("{}:{}: the test module `{name}`", self.path, self.line),
            None => format!("{}: the test file", self.path),
        }
    }
}

/// What the check found.
#[derive(Debug, Default)]
pub struct Reasons {
    /// How many test modules and test files it read.
    pub checked: usize,
    /// The places without a reason line.
    pub missing: Vec<Place>,
    /// The places whose reason says that the CLI could own their tests.
    pub moving_up: Vec<Place>,
}

/// Read the sources under `root` and sort every test module and test file
/// into those with a reason and those without one.
pub fn check(root: &Path) -> Result<Reasons> {
    let mut reasons = Reasons::default();
    let mut sources = Vec::new();
    // The test modules beside the code: every crate's `src`, the xtask
    // sources, and the blackbox UI suite's own sources. The test files: every
    // crate's `tests` and the xtask's.
    let mut module_roots = vec![root.join("xtask/src"), root.join("tests/ui-blackbox/src")];
    let mut file_roots = vec![root.join("xtask/tests")];
    for entry in std::fs::read_dir(root.join("crates")).context("cannot list crates/")? {
        let crate_dir = entry?.path();
        module_roots.push(crate_dir.join("src"));
        file_roots.push(crate_dir.join("tests"));
    }
    for dir in &module_roots {
        rust_files(dir, &mut sources)?;
    }
    let mut test_files = Vec::new();
    for dir in &file_roots {
        rust_files(dir, &mut test_files)?;
    }
    let relative = |path: &Path| {
        path.strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    };
    for path in sources {
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        for (line, module, reason) in test_modules(&text) {
            let place = Place {
                path: relative(&path),
                line,
                module: Some(module),
            };
            reasons.sort(place, reason);
        }
    }
    for path in test_files {
        let rel = relative(&path);
        if rel.starts_with(CLI_E2E) {
            continue;
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let lines: Vec<&str> = text.lines().collect();
        // A file of helpers that the test files share holds no tests.
        if !lines.iter().any(|l| is_test_fn(l)) {
            continue;
        }
        let place = Place {
            path: rel,
            line: 1,
            module: None,
        };
        reasons.sort(place, reason_at_top(&lines, 0));
    }
    reasons
        .missing
        .sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
    reasons
        .moving_up
        .sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
    Ok(reasons)
}

impl Reasons {
    /// What is wrong with the count of places that wait to move up, if
    /// anything: more than the ceiling allows, or fewer with the ceiling
    /// not lowered to match.
    pub fn moving_up_against_ceiling(&self) -> Option<String> {
        let waiting = self.moving_up.len();
        if waiting > MOVES_UP_CEILING {
            let places: Vec<String> = self.moving_up.iter().map(Place::describe).collect();
            Some(format!(
                "{waiting} test places wait to move up to the CLI, more than the {MOVES_UP_CEILING} that MOVES_UP_CEILING (xtask/src/test_reasons.rs) allows. Give the CLI the reply that such a test lacks and move the test up, or say why the CLI and the UI could not own it. The places: {}",
                places.join(", ")
            ))
        } else if waiting < MOVES_UP_CEILING {
            Some(format!(
                "{waiting} test places wait to move up to the CLI, fewer than the ceiling of {MOVES_UP_CEILING}. Lower MOVES_UP_CEILING in xtask/src/test_reasons.rs to {waiting}, so that the count cannot rise again"
            ))
        } else {
            None
        }
    }

    fn sort(&mut self, place: Place, reason: Option<String>) {
        self.checked += 1;
        match reason {
            None => self.missing.push(place),
            Some(text) if text.starts_with(MOVES_UP) => self.moving_up.push(place),
            Some(_) => {}
        }
    }
}

/// The report in words: one line when every place has its reason, else each
/// place without one and what to do about it.
pub fn report(reasons: &Reasons) -> String {
    let waiting = match reasons.moving_up.len() {
        0 => String::new(),
        1 => "; 1 of them waits to move up to the CLI".to_owned(),
        n => format!("; {n} of them wait to move up to the CLI"),
    };
    if reasons.missing.is_empty() {
        return format!(
            "test reasons: each of the {} test modules and test files below the CLI and the UI says why it is there{waiting}.",
            reasons.checked
        );
    }
    let mut out = format!(
        "test reasons: {} of {} test modules and test files do not say why the CLI and the UI could not own their tests (AGENTS.md, section 5):\n",
        reasons.missing.len(),
        reasons.checked
    );
    for place in &reasons.missing {
        out.push_str("  ");
        out.push_str(&place.describe());
        out.push('\n');
    }
    out.push_str(&format!(
        "Next step: move these tests up into the CLI e2e tests ({CLI_E2E}/), or give each place one line that starts with `{REASON}` and says why. Put the line right above `#[cfg(test)]`, or at the top of the module or the test file. If the CLI could own the tests but cannot yet, write `{REASON} {MOVES_UP}: <what the CLI still lacks>`."
    ));
    out
}

/// Every `.rs` file under `dir`, in a stable order. A missing folder has none.
fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    let mut paths: Vec<_> = entries
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<_>>()
        .with_context(|| format!("cannot list {}", dir.display()))?;
    paths.sort();
    for path in paths {
        if path.is_dir() {
            rust_files(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

/// The test modules in a Rust source: for each, the line of its `mod`
/// keyword (1-based), its name, and its reason if it gives one. A module
/// that only the tests build but that holds no `#[test]` (helpers for other
/// tests) needs no reason.
fn test_modules(source: &str) -> Vec<(usize, String, Option<String>)> {
    let lines: Vec<&str> = source.lines().collect();
    let mut out = Vec::new();
    for range in test_code::test_ranges(source) {
        let attribute = range.start as usize - 1;
        let end = (range.end as usize - 1).min(lines.len());
        // The item follows the `cfg` line, after any other attributes and
        // comments.
        let Some(item) = (attribute + 1..end).find(|&i| {
            let t = lines[i].trim();
            !(t.starts_with("#[") || t.starts_with("//"))
        }) else {
            continue;
        };
        let Some(name) = module_name(lines[item]) else {
            continue;
        };
        if !lines[item..end].iter().any(|l| is_test_fn(l)) {
            continue;
        }
        let above = reason_above(&lines, item);
        let reason = above.or_else(|| reason_at_top(&lines, item + 1));
        out.push((item + 1, name, reason));
    }
    out
}

/// The name of the module that a line opens (`mod tests {`, `pub(crate) mod
/// x {`, `mod x;`), if it opens one.
fn module_name(line: &str) -> Option<String> {
    let mut rest = line.trim();
    if let Some(after) = rest.strip_prefix("pub") {
        rest = after.trim_start();
        if rest.starts_with('(') {
            rest = rest.split_once(')')?.1.trim_start();
        }
    }
    let rest = rest.strip_prefix("mod ")?;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Whether a line marks a test function.
fn is_test_fn(line: &str) -> bool {
    line.trim_start().starts_with("#[test]")
}

/// The reason in the comments and attributes right above line `item` (the
/// `#[cfg(test)]` line, the other attributes, and the comments over them),
/// up to the first blank line or code.
fn reason_above(lines: &[&str], item: usize) -> Option<String> {
    lines[..item]
        .iter()
        .rev()
        .take_while(|l| {
            let t = l.trim();
            t.starts_with("//") || t.starts_with("#[")
        })
        .find_map(|l| reason_in(l))
}

/// The reason among the lines that open a module body or a file at `start`:
/// blank lines, comments, inner attributes, `use` and `mod x;` lines, up to
/// the first other code.
fn reason_at_top(lines: &[&str], start: usize) -> Option<String> {
    let mut in_use = false;
    for line in lines.iter().skip(start) {
        let t = line.trim();
        if in_use {
            in_use = !t.ends_with(';');
            continue;
        }
        if let Some(reason) = reason_in(t) {
            return Some(reason);
        }
        let opening = t.is_empty()
            || t.starts_with("//")
            || t.starts_with("#![")
            || (t.starts_with("mod ") && t.ends_with(';'));
        if opening {
            continue;
        }
        let used = t.strip_prefix("pub ").unwrap_or(t);
        if used.starts_with("use ") {
            in_use = !t.ends_with(';');
            continue;
        }
        break;
    }
    None
}

/// The reason that a comment line gives, if it is a reason line with words
/// after the colon.
fn reason_in(line: &str) -> Option<String> {
    let text = line.trim().strip_prefix(REASON)?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

// Why not the CLI or the UI: no command or window runs xtask. This check
// reads the workspace's own sources, which no command of loveletter sees.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    // The sources below are one-line strings on purpose: a `#[cfg(test)]`
    // at the start of a line in this file would count as a module of it.

    #[test]
    fn a_module_with_the_reason_above_or_at_the_top_passes() {
        let above = "fn a() {}\n// Why not the CLI or the UI: pure arithmetic.\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n";
        let top = "#[cfg(test)]\n#[allow(clippy::unwrap_used)]\nmod tests {\n    #![allow(clippy::expect_used)]\n    use super::{\n        a,\n    };\n    // Why not the CLI or the UI: a private invariant.\n    #[test]\n    fn t() {}\n}\n";
        assert_eq!(
            test_modules(above),
            vec![(4, "tests".to_owned(), Some("pure arithmetic.".to_owned()))]
        );
        assert_eq!(
            test_modules(top),
            vec![(
                3,
                "tests".to_owned(),
                Some("a private invariant.".to_owned())
            )]
        );
    }

    #[test]
    fn a_module_without_a_reason_or_with_an_empty_one_is_found() {
        let none = "// Tests of the arithmetic.\n#[cfg(all(test, not(target_os = \"macos\")))]\npub(crate) mod linux_only {\n    use super::*;\n    #[test]\n    fn t() {}\n    // Why not the CLI or the UI: too late, after the first test.\n}\n";
        let empty = "#[cfg(test)]\nmod tests {\n    // Why not the CLI or the UI:\n    #[test]\n    fn t() {}\n}\n";
        let apart = "// Why not the CLI or the UI: a blank line parts it from the module.\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n";
        assert_eq!(test_modules(none), vec![(3, "linux_only".to_owned(), None)]);
        assert_eq!(test_modules(empty), vec![(2, "tests".to_owned(), None)]);
        assert_eq!(test_modules(apart), vec![(4, "tests".to_owned(), None)]);
    }

    #[test]
    fn helpers_and_items_that_only_the_tests_build_need_no_reason() {
        let helpers = "#[cfg(test)]\nmod fixtures {\n    pub fn font() {}\n}\n#[cfg(test)]\nfn helper() {}\n#[cfg(any(test, target_os = \"macos\"))]\nmod both {\n    #[test]\n    fn t() {}\n}\n";
        assert!(test_modules(helpers).is_empty());
    }

    #[test]
    fn the_report_names_each_place_and_the_next_step() {
        let mut reasons = Reasons::default();
        let place = |module: Option<&str>| Place {
            path: "crates/a/src/lib.rs".into(),
            line: 9,
            module: module.map(str::to_owned),
        };
        reasons.sort(place(Some("tests")), None);
        reasons.sort(
            place(None),
            Some("moves up to the CLI: the reply lacks the count.".into()),
        );
        let text = report(&reasons);
        assert!(text.contains("1 of 2 test modules"), "{text}");
        assert!(
            text.contains("crates/a/src/lib.rs:9: the test module `tests`"),
            "{text}"
        );
        assert!(text.contains("Next step:"), "{text}");
        assert_eq!(reasons.moving_up.len(), 1);
        reasons.missing.clear();
        assert!(report(&reasons).contains("1 of them waits"));
    }

    #[test]
    fn every_test_below_the_cli_and_the_ui_says_why_it_is_there() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let reasons = check(root).unwrap();
        assert!(
            reasons.checked > 100,
            "the check found only {} test modules and files; does it still read the right folders?",
            reasons.checked
        );
        assert!(reasons.missing.is_empty(), "{}", report(&reasons));
        if let Some(wrong) = reasons.moving_up_against_ceiling() {
            panic!("{wrong}");
        }
    }
}
