//! Reading, merging and writing lcov tracefiles, and counting what they
//! cover. llvm-cov writes one tracefile per test layer and platform. This
//! module counts the merged total, so a layer's share and the cross-platform
//! total come from the same arithmetic.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Lines and functions covered, out of how many.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub lines_covered: u64,
    pub lines_count: u64,
    pub functions_covered: u64,
    pub functions_count: u64,
}

impl Counts {
    pub fn lines_percent(&self) -> f64 {
        percent(self.lines_covered, self.lines_count)
    }

    pub fn functions_percent(&self) -> f64 {
        percent(self.functions_covered, self.functions_count)
    }
}

fn percent(covered: u64, count: u64) -> f64 {
    if count == 0 {
        0.0
    } else {
        covered as f64 * 100.0 / count as f64
    }
}

/// One source file's hits: per line, and per function (by its symbol name,
/// with the line it starts on).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FileHits {
    pub lines: BTreeMap<u32, u64>,
    pub functions: BTreeMap<String, (u32, u64)>,
}

/// A tracefile: every source file measured in it, by path.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Tracefile {
    pub files: BTreeMap<String, FileHits>,
}

impl Tracefile {
    /// Read lcov text. Paths under `root` become relative to it, so the same
    /// source file measured on two machines (`/Users/…/loveletter/crates/x.rs`
    /// and `/home/…/loveletter/crates/x.rs`) is one file. Windows writes
    /// `C:\…\loveletter\crates\x.rs`: the same file again, so the relative
    /// path is written with `/` whichever system measured it. The records
    /// that lcov uses for branches and summaries are recomputed, not read.
    pub fn parse(text: &str, root: &str) -> Self {
        let root = root.trim_end_matches(['/', '\\']);
        let mut out = Tracefile::default();
        let mut current: Option<String> = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some(path) = line.strip_prefix("SF:") {
                let relative = path
                    .strip_prefix(root)
                    .and_then(|p| p.strip_prefix(['/', '\\']))
                    .filter(|_| !root.is_empty())
                    .map_or_else(|| path.to_owned(), |p| p.replace('\\', "/"));
                out.files.entry(relative.clone()).or_default();
                current = Some(relative);
                continue;
            }
            if line == "end_of_record" {
                current = None;
                continue;
            }
            let Some(file) = current.as_ref().and_then(|f| out.files.get_mut(f)) else {
                continue;
            };
            if let Some(rest) = line.strip_prefix("DA:") {
                let mut parts = rest.split(',');
                let (Some(number), Some(hits)) = (parts.next(), parts.next()) else {
                    continue;
                };
                let (Ok(number), Ok(hits)) = (number.parse::<u32>(), parse_hits(hits)) else {
                    continue;
                };
                *file.lines.entry(number).or_default() += hits;
            } else if let Some(rest) = line.strip_prefix("FNDA:") {
                let Some((hits, name)) = rest.split_once(',') else {
                    continue;
                };
                let Ok(hits) = parse_hits(hits) else {
                    continue;
                };
                file.functions.entry(name.to_owned()).or_default().1 += hits;
            } else if let Some(rest) = line.strip_prefix("FN:") {
                // `FN:<line>,<name>`, or lcov 2's `FN:<line>,<end line>,<name>`.
                let Some((start, rest)) = rest.split_once(',') else {
                    continue;
                };
                let name = match rest.split_once(',') {
                    Some((end, name)) if end.chars().all(|c| c.is_ascii_digit()) => name,
                    _ => rest,
                };
                let Ok(start) = start.parse::<u32>() else {
                    continue;
                };
                file.functions.entry(name.to_owned()).or_default().0 = start;
            }
        }
        out
    }

    /// Add another tracefile's hits to this one's. A line or function that
    /// either one measured counts as measured, and the hits add up.
    pub fn merge(&mut self, other: &Tracefile) {
        for (path, theirs) in &other.files {
            let ours = self.files.entry(path.clone()).or_default();
            for (number, hits) in &theirs.lines {
                *ours.lines.entry(*number).or_default() += hits;
            }
            for (name, (start, hits)) in &theirs.functions {
                let entry = ours.functions.entry(name.clone()).or_default();
                if entry.0 == 0 {
                    entry.0 = *start;
                }
                entry.1 += hits;
            }
        }
    }

    /// Keep only the files that `keep` accepts.
    pub fn retain_files(&mut self, keep: impl Fn(&str) -> bool) {
        self.files.retain(|path, _| keep(path));
    }

    pub fn counts(&self) -> Counts {
        let mut c = Counts::default();
        for file in self.files.values() {
            c.lines_count += file.lines.len() as u64;
            c.lines_covered += file.lines.values().filter(|h| **h > 0).count() as u64;
            c.functions_count += file.functions.len() as u64;
            c.functions_covered += file.functions.values().filter(|(_, h)| *h > 0).count() as u64;
        }
        c
    }

    /// The tracefile as lcov text, with the summary records that genhtml reads.
    pub fn to_lcov(&self) -> String {
        let mut out = String::new();
        for (path, file) in &self.files {
            out.push_str("SF:");
            out.push_str(path);
            out.push('\n');
            for (name, (start, _)) in &file.functions {
                out.push_str(&format!("FN:{start},{name}\n"));
            }
            for (name, (_, hits)) in &file.functions {
                out.push_str(&format!("FNDA:{hits},{name}\n"));
            }
            let functions_hit = file.functions.values().filter(|(_, h)| *h > 0).count();
            out.push_str(&format!(
                "FNF:{}\nFNH:{functions_hit}\n",
                file.functions.len()
            ));
            for (number, hits) in &file.lines {
                out.push_str(&format!("DA:{number},{hits}\n"));
            }
            let lines_hit = file.lines.values().filter(|h| **h > 0).count();
            out.push_str(&format!("LF:{}\nLH:{lines_hit}\n", file.lines.len()));
            out.push_str("end_of_record\n");
        }
        out
    }
}

/// llvm-cov writes very large counts in exponent form now and then.
fn parse_hits(text: &str) -> Result<u64, std::num::ParseFloatError> {
    let text = text.trim();
    match text.parse::<u64>() {
        Ok(n) => Ok(n),
        Err(_) => text.parse::<f64>().map(|f| f.max(0.0) as u64),
    }
}

// Why not the CLI or the UI: no command or window runs xtask. These tests
// check the arithmetic behind every coverage number, and `cargo xtask coverage`
// would need an instrumented build of the whole workspace for each case.
#[cfg(test)]
mod tests {
    use super::*;

    const MAC: &str = "SF:/Users/me/loveletter/crates/a.rs\n\
        FN:3,_RNvf\n\
        FN:9,12,_RNvg\n\
        FNDA:2,_RNvf\n\
        FNDA:0,_RNvg\n\
        DA:3,2\n\
        DA:4,0\n\
        DA:9,0\n\
        LF:3\nLH:1\n\
        end_of_record\n";
    const LINUX: &str = "SF:/home/runner/work/loveletter/crates/a.rs\n\
        FN:9,_RNvg\n\
        FNDA:1,_RNvg\n\
        DA:4,0\n\
        DA:9,1\n\
        end_of_record\n\
        SF:/home/runner/work/loveletter/crates/gtk.rs\n\
        DA:1,5\n\
        end_of_record\n";

    #[test]
    fn paths_become_relative_to_the_workspace() {
        let t = Tracefile::parse(MAC, "/Users/me/loveletter/");
        assert_eq!(t.files.keys().collect::<Vec<_>>(), ["crates/a.rs"]);
        // A path outside the root stays as it was.
        let t = Tracefile::parse(MAC, "/elsewhere");
        assert!(t.files.contains_key("/Users/me/loveletter/crates/a.rs"));
    }

    #[test]
    fn paths_measured_in_the_windows_vm_become_the_same_workspace_paths() {
        // Windows names a file with a drive letter and backslashes. The
        // first measured run there kept such names whole, so the same file
        // would have been a second file in the report.
        let guest = "SF:C:\\loveletter-vm\\tree\\crates\\a.rs\nDA:3,1\nend_of_record\n\
            SF:C:\\Users\\loveletter\\.cargo\\registry\\src\\x\\lib.rs\nDA:1,1\nend_of_record\n";
        let t = Tracefile::parse(guest, "C:\\loveletter-vm\\tree");
        assert_eq!(
            t.files.keys().collect::<Vec<_>>(),
            [
                "C:\\Users\\loveletter\\.cargo\\registry\\src\\x\\lib.rs",
                "crates/a.rs"
            ]
        );
        // The file of the workspace merges with the Mac's measurement of it.
        let mut mac = Tracefile::parse(MAC, "/Users/me/loveletter");
        let before = mac.files["crates/a.rs"].lines[&3];
        mac.merge(&t);
        assert_eq!(mac.files["crates/a.rs"].lines[&3], before + 1);
    }

    #[test]
    fn paths_measured_in_the_macos_vm_become_workspace_paths() {
        // The VM builds its own copy of the tree in the guest account's home.
        let guest = "SF:/Users/lume/loveletter/crates/a.rs\nDA:3,1\nend_of_record\n\
            SF:/Users/lume/.cargo/registry/src/x/lib.rs\nDA:1,1\nend_of_record\n";
        let mut t = Tracefile::parse(guest, "/Users/lume/loveletter");
        t.retain_files(|p| !p.starts_with('/'));
        assert_eq!(t.files.keys().collect::<Vec<_>>(), ["crates/a.rs"]);
        let mut mac = Tracefile::parse(MAC, "/Users/me/loveletter");
        mac.merge(&t);
        assert_eq!(mac.files["crates/a.rs"].lines[&3], 3);
    }

    #[test]
    fn counts_lines_and_functions_in_both_fn_forms() {
        let t = Tracefile::parse(MAC, "/Users/me/loveletter");
        assert_eq!(
            t.counts(),
            Counts {
                lines_covered: 1,
                lines_count: 3,
                functions_covered: 1,
                functions_count: 2,
            }
        );
        assert_eq!(t.files["crates/a.rs"].functions["_RNvg"], (9, 0));
    }

    #[test]
    fn merging_two_platforms_unites_the_same_file() {
        let mut t = Tracefile::parse(MAC, "/Users/me/loveletter");
        t.merge(&Tracefile::parse(LINUX, "/home/runner/work/loveletter"));
        let c = t.counts();
        // a.rs: lines 3 and 9 hit, 4 not; gtk.rs: line 1 hit.
        assert_eq!((c.lines_covered, c.lines_count), (3, 4));
        assert_eq!((c.functions_covered, c.functions_count), (2, 2));
        assert_eq!(t.files["crates/a.rs"].lines[&9], 1);
    }

    #[test]
    fn written_lcov_reads_back_the_same() {
        let mut t = Tracefile::parse(MAC, "/Users/me/loveletter");
        t.merge(&Tracefile::parse(LINUX, "/home/runner/work/loveletter"));
        let text = t.to_lcov();
        assert!(text.contains("LF:3\nLH:2\n"), "{text}");
        assert_eq!(Tracefile::parse(&text, ""), t);
    }

    #[test]
    fn exponent_counts_and_junk_lines_do_not_break_reading() {
        let t = Tracefile::parse(
            "TN:\nSF:x.rs\nDA:1,1.5e3\nDA:oops\nBRDA:1,0,0,1\nDA:2,0\nend_of_record\nDA:9,9\n",
            "",
        );
        assert_eq!(t.files["x.rs"].lines[&1], 1500);
        assert_eq!(t.counts().lines_count, 2);
    }

    #[test]
    fn percent_of_nothing_is_zero() {
        assert_eq!(Counts::default().lines_percent(), 0.0);
    }
}
