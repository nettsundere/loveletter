//! Coverage slices: what one test command measured on one platform, kept
//! apart so that the next command replaces only its own.
//!
//! A slice is one layer on one platform (`cli`, `crate`), or one scenario
//! file of the UI layer. So a run of two scenarios refreshes those two slices
//! and leaves the other ninety alone. Each slice records when it was taken,
//! from which commit, whether the tree had changes, and whether its tests
//! passed. It also records the fingerprint of every source file that it
//! measured, as the file was before the build. A slice whose file has changed
//! since then is stale for that file. Its line marks may no longer fit the
//! code, and the report says so.
//!
//! Slices live in `target/coverage/slices/<platform>/<layer>/<part>.json`,
//! one small JSON file each. A slice holds which lines and functions are code
//! and which of them ran, as ranges (`3-9,12`). Hit counts are not kept. A
//! line either ran or did not, which is all that the report and the check
//! need, and a slice stays a few hundred kilobytes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::lcov::{FileHits, Tracefile};

/// When a slice was taken and from which tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// Seconds since 1970, UTC.
    pub taken_at: u64,
    /// The commit checked out, abbreviated; empty when unknown.
    pub commit: String,
    /// Whether the tree had changes that the commit does not hold.
    pub dirty: bool,
}

impl Stamp {
    /// Now, and the tree at `root` as git sees it. A run in the macOS VM or
    /// the Linux container has no usable git, so the Mac passes what it saw
    /// in `LOVELETTER_TREE_COMMIT` and `LOVELETTER_TREE_DIRTY`.
    pub fn now(root: &Path) -> Self {
        let (commit, dirty) = match std::env::var("LOVELETTER_TREE_COMMIT") {
            Ok(commit) => (
                commit,
                std::env::var("LOVELETTER_TREE_DIRTY").is_ok_and(|d| d == "1"),
            ),
            Err(_) => tree_state(root),
        };
        Stamp {
            taken_at: unix_now(),
            commit,
            dirty,
        }
    }

    /// The two environment variables that carry a copy of this tree into a
    /// VM or a container: the commit that it starts from, and whether it
    /// holds changes. They are `NAME=value` pairs of letters and digits only.
    pub fn env_for_copy(commit: &str, dirty: bool) -> [(String, String); 2] {
        let commit: String = commit
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        [
            ("LOVELETTER_TREE_COMMIT".to_owned(), commit),
            (
                "LOVELETTER_TREE_DIRTY".to_owned(),
                if dirty { "1" } else { "0" }.to_owned(),
            ),
        ]
    }
}

/// The checked-out commit and whether tracked files differ from it.
fn tree_state(root: &Path) -> (String, bool) {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    let commit = git(&["rev-parse", "--short=12", "HEAD"]).unwrap_or_default();
    let dirty =
        git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    (commit, dirty)
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What one test command measured on one platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slice {
    pub platform: String,
    pub layer: String,
    /// The scenario file for the UI layer, or `all` for a layer that ran whole.
    pub part: String,
    #[serde(flatten)]
    pub stamp: Stamp,
    /// Whether the tests of this slice passed.
    pub passed: bool,
    /// For a UI scenario that failed and then passed when it ran a second
    /// time: the step that failed in its first run. The slice is of the
    /// second run. `None` for a scenario that needed one run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_first: Option<String>,
    pub files: BTreeMap<String, SliceFile>,
}

/// One source file in a slice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SliceFile {
    /// The file's fingerprint when the slice was taken; empty when the file
    /// was not there before the build.
    pub source: String,
    /// Lines that are code, and the ones among them that ran, as ranges.
    pub lines: String,
    pub lines_run: String,
    /// The lines that functions start on, and the ones whose function ran.
    pub functions: String,
    pub functions_run: String,
}

impl Slice {
    /// A slice built from a measured tracefile (with paths relative to the
    /// workspace) and from the fingerprints taken before the build.
    pub fn new(
        id: (&str, &str, &str),
        stamp: Stamp,
        passed: bool,
        measured: &Tracefile,
        sources: &BTreeMap<String, String>,
    ) -> Self {
        let files = measured
            .files
            .iter()
            .map(|(path, hits)| {
                let mut functions = BTreeSet::new();
                let mut functions_run = BTreeSet::new();
                for (start, count) in hits.functions.values() {
                    functions.insert(*start);
                    if *count > 0 {
                        functions_run.insert(*start);
                    }
                }
                let file = SliceFile {
                    source: sources.get(path).cloned().unwrap_or_default(),
                    lines: ranges(hits.lines.keys().copied()),
                    lines_run: ranges(hits.lines.iter().filter(|(_, h)| **h > 0).map(|(n, _)| *n)),
                    functions: ranges(functions.into_iter()),
                    functions_run: ranges(functions_run.into_iter()),
                };
                (path.clone(), file)
            })
            .collect();
        Slice {
            platform: id.0.to_owned(),
            layer: id.1.to_owned(),
            part: id.2.to_owned(),
            stamp,
            passed,
            failed_first: None,
            files,
        }
    }

    /// The same slice, with the step that failed in the scenario's first
    /// run (see [`Slice::failed_first`]).
    pub fn after_a_first_failure(mut self, step: Option<String>) -> Self {
        self.failed_first = step;
        self
    }

    /// The slice as a tracefile: a line or function that ran counts one hit.
    /// Functions are known by the line they start on.
    pub fn tracefile(&self) -> Tracefile {
        let mut out = Tracefile::default();
        for (path, file) in &self.files {
            let mut hits = FileHits::default();
            let run: BTreeSet<u32> = parse_ranges(&file.lines_run).into_iter().collect();
            for n in parse_ranges(&file.lines) {
                hits.lines.insert(n, u64::from(run.contains(&n)));
            }
            let run: BTreeSet<u32> = parse_ranges(&file.functions_run).into_iter().collect();
            for n in parse_ranges(&file.functions) {
                hits.functions
                    .insert(format!("line {n}"), (n, u64::from(run.contains(&n))));
            }
            out.files.insert(path.clone(), hits);
        }
        out
    }

    /// The files that this slice measured and that have changed since it was
    /// taken (or are gone). `current` gives each file's fingerprint now.
    pub fn changed_files(&self, current: &mut impl FnMut(&str) -> Option<String>) -> Vec<String> {
        self.files
            .iter()
            .filter(|(path, file)| {
                file.source.is_empty() || current(path) != Some(file.source.clone())
            })
            .map(|(path, _)| path.clone())
            .collect()
    }

    pub(crate) fn path(&self, dir: &Path) -> PathBuf {
        dir.join(&self.platform)
            .join(&self.layer)
            .join(format!("{}.json", self.part))
    }

    /// Write the slice into `dir`, replacing the one with the same platform,
    /// layer and part.
    pub fn write(&self, dir: &Path) -> Result<PathBuf> {
        for name in [&self.platform, &self.layer, &self.part] {
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                bail!("`{name}` cannot name a coverage slice; use letters, digits and _");
            }
        }
        let path = self.path(dir);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Write it beside the old slice and rename it, so that an assembly
        // running at the same time reads the old slice or the new one, never
        // half of one.
        let partial = path.with_extension("json.partial");
        std::fs::write(&partial, serde_json::to_string(self)?)
            .with_context(|| format!("write {}", partial.display()))?;
        std::fs::rename(&partial, &path).with_context(|| format!("write {}", path.display()))?;
        Ok(path)
    }
}

/// Every slice under `dir` (`<platform>/<layer>/<part>.json`). A file that
/// is not a slice is reported and skipped.
pub fn read_all(dir: &Path) -> Result<Vec<Slice>> {
    let mut found = Vec::new();
    let mut paths = Vec::new();
    for platform in sorted_entries(dir) {
        for layer in sorted_entries(&platform) {
            for part in sorted_entries(&layer) {
                if part.extension().is_some_and(|e| e == "json") {
                    paths.push(part);
                }
            }
        }
    }
    for path in paths {
        let text =
            std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        match serde_json::from_str::<Slice>(&text) {
            Ok(slice) => found.push(slice),
            Err(e) => eprintln!(
                "coverage: {} is not a coverage slice ({e}); it is left out. Delete it, or run the tests it came from again",
                path.display()
            ),
        }
    }
    Ok(found)
}

fn sorted_entries(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    out.sort();
    out
}

/// A stable fingerprint of a file's bytes (64-bit FNV-1a, in hex). It is the
/// same on every platform and toolchain, so that a slice taken in the VM or
/// the container can be compared with the Mac's tree.
pub fn fingerprint(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The fingerprint of every Rust source under `root`, by workspace-relative
/// path. Build outputs (`target*`) and hidden directories are skipped.
pub fn snapshot_sources(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    let mut frontier = vec![root.to_path_buf()];
    while let Some(dir) = frontier.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if !name.starts_with('.') && !name.starts_with("target") {
                    frontier.push(path);
                }
            } else if name.ends_with(".rs")
                && let Ok(relative) = path.strip_prefix(root)
                && let Ok(bytes) = std::fs::read(&path)
            {
                // With `/` on every system, as the slices name their files.
                out.insert(
                    relative.to_string_lossy().replace('\\', "/"),
                    fingerprint(&bytes),
                );
            }
        }
    }
    Ok(out)
}

/// Line numbers as ranges: `[3,4,5,9]` is `3-5,9`. The input must be
/// ascending.
pub fn ranges(numbers: impl Iterator<Item = u32>) -> String {
    let mut out = String::new();
    let mut run: Option<(u32, u32)> = None;
    let flush = |out: &mut String, (a, b): (u32, u32)| {
        if !out.is_empty() {
            out.push(',');
        }
        if a == b {
            out.push_str(&a.to_string());
        } else {
            out.push_str(&format!("{a}-{b}"));
        }
    };
    for n in numbers {
        run = match run {
            Some((a, b)) if n == b + 1 => Some((a, n)),
            Some(r) => {
                flush(&mut out, r);
                Some((n, n))
            }
            None => Some((n, n)),
        };
    }
    if let Some(r) = run {
        flush(&mut out, r);
    }
    out
}

/// The numbers that `ranges` wrote. Anything unreadable is skipped.
pub fn parse_ranges(text: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for part in text.split(',').filter(|p| !p.is_empty()) {
        match part.split_once('-') {
            Some((a, b)) => {
                if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>())
                    && a <= b
                {
                    out.extend(a..=b);
                }
            }
            None => {
                if let Ok(n) = part.parse() {
                    out.push(n);
                }
            }
        }
    }
    out
}

// Why not the CLI or the UI: no command or window runs xtask. Through
// `cargo xtask`, each case of slice replacement and staleness would need an
// instrumented build and a test run.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn stamp(at: u64) -> Stamp {
        Stamp {
            taken_at: at,
            commit: "fc557a6".into(),
            dirty: true,
        }
    }

    fn measured() -> Tracefile {
        Tracefile::parse(
            "SF:/Users/lume/loveletter/crates/a.rs\nFN:3,_RNvf\nFN:9,_RNvg\nFNDA:2,_RNvf\nFNDA:0,_RNvg\n\
             DA:3,2\nDA:4,1\nDA:5,0\nDA:9,0\nend_of_record\n",
            "/Users/lume/loveletter",
        )
    }

    #[test]
    fn a_slice_keeps_the_step_that_failed_in_a_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let step = "[navigate] step 26: ExpectValueContains(\"editor-view\", \"editor:l:\")";
        let plain = Slice::new(
            ("linux", "ui", "kern"),
            stamp(1),
            true,
            &measured(),
            &BTreeMap::new(),
        );
        let again = Slice::new(
            ("linux", "ui", "navigate"),
            stamp(1),
            true,
            &measured(),
            &BTreeMap::new(),
        )
        .after_a_first_failure(Some(step.to_owned()));
        let plain_path = plain.write(dir.path()).unwrap();
        again.write(dir.path()).unwrap();
        // A slice of one run is written as before, so slices from before
        // the field read the same.
        assert!(
            !std::fs::read_to_string(plain_path)
                .unwrap()
                .contains("failed_first")
        );
        let read = read_all(dir.path()).unwrap();
        let by_part = |part: &str| read.iter().find(|s| s.part == part).unwrap();
        assert_eq!(by_part("kern").failed_first, None);
        assert_eq!(by_part("navigate").failed_first.as_deref(), Some(step));
    }

    #[test]
    fn ranges_round_trip() {
        assert_eq!(ranges([3, 4, 5, 9, 11, 12].into_iter()), "3-5,9,11-12");
        assert_eq!(ranges(std::iter::empty()), "");
        assert_eq!(parse_ranges("3-5,9,11-12"), [3, 4, 5, 9, 11, 12]);
        assert_eq!(parse_ranges("x,7,9-8,"), [7]);
    }

    #[test]
    fn a_slice_keeps_which_lines_and_functions_ran() {
        let sources = BTreeMap::from([("crates/a.rs".to_owned(), "abc".to_owned())]);
        let s = Slice::new(
            ("macos", "ui", "editor"),
            stamp(1),
            true,
            &measured(),
            &sources,
        );
        let f = &s.files["crates/a.rs"];
        assert_eq!((f.lines.as_str(), f.lines_run.as_str()), ("3-5,9", "3-4"));
        assert_eq!(
            (f.functions.as_str(), f.functions_run.as_str()),
            ("3,9", "3")
        );
        assert_eq!(f.source, "abc");
        let c = s.tracefile().counts();
        assert_eq!((c.lines_covered, c.lines_count), (2, 4));
        assert_eq!((c.functions_covered, c.functions_count), (1, 2));
    }

    #[test]
    fn a_slice_replaces_only_its_own_part() {
        let dir = tempfile::tempdir().unwrap();
        let sources = BTreeMap::new();
        let old = Slice::new(
            ("macos", "ui", "editor"),
            stamp(1),
            true,
            &measured(),
            &sources,
        );
        let other = Slice::new(
            ("macos", "ui", "kern"),
            stamp(1),
            true,
            &measured(),
            &sources,
        );
        old.write(dir.path()).unwrap();
        other.write(dir.path()).unwrap();
        let new = Slice::new(
            ("macos", "ui", "editor"),
            stamp(2),
            false,
            &Tracefile::default(),
            &sources,
        );
        new.write(dir.path()).unwrap();
        let all = read_all(dir.path()).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0], new);
        assert_eq!(all[1], other);
    }

    #[test]
    fn a_slice_name_that_is_not_a_plain_word_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let s = Slice::new(
            ("macos", "ui", "../x"),
            stamp(1),
            true,
            &Tracefile::default(),
            &BTreeMap::new(),
        );
        assert!(s.write(dir.path()).is_err());
    }

    #[test]
    fn a_slice_is_stale_where_its_files_changed_since() {
        let sources = BTreeMap::from([("crates/a.rs".to_owned(), fingerprint(b"fn a() {}"))]);
        let s = Slice::new(
            ("linux", "cli", "all"),
            stamp(1),
            true,
            &measured(),
            &sources,
        );
        let mut same = |_: &str| Some(fingerprint(b"fn a() {}"));
        assert!(s.changed_files(&mut same).is_empty());
        let mut edited = |_: &str| Some(fingerprint(b"fn a() { b() }"));
        assert_eq!(s.changed_files(&mut edited), ["crates/a.rs"]);
        let mut gone = |_: &str| None;
        assert_eq!(s.changed_files(&mut gone), ["crates/a.rs"]);
        // A file that appeared after the fingerprints were taken is never fresh.
        let s = Slice::new(
            ("linux", "cli", "all"),
            stamp(1),
            true,
            &measured(),
            &BTreeMap::new(),
        );
        assert_eq!(s.changed_files(&mut same), ["crates/a.rs"]);
    }

    #[test]
    fn sources_are_fingerprinted_without_build_outputs() {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in [
            ("crates/a/src/lib.rs", "a"),
            ("target/debug/build/out.rs", "b"),
            ("target-linux/x.rs", "c"),
            (".git/x.rs", "d"),
            ("crates/a/notes.md", "e"),
        ] {
            let p = dir.path().join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let s = snapshot_sources(dir.path()).unwrap();
        assert_eq!(s.keys().collect::<Vec<_>>(), ["crates/a/src/lib.rs"]);
        assert_eq!(s["crates/a/src/lib.rs"], fingerprint(b"a"));
        assert_ne!(fingerprint(b"a"), fingerprint(b"b"));
    }
}
