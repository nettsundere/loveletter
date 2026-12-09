//! Which parts of the sources are test code, left out of the coverage report.
//! The report shows how much of the product the tests cover. So the tests
//! themselves (a `tests/` folder, a `#[cfg(test)]` module beside the code)
//! are neither counted as lines to cover nor shown as files.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use crate::lcov::Tracefile;

/// Whether a source path (relative to the workspace) is a test file: under
/// a `tests/` folder anywhere in the tree (`crates/x/tests/…`, `tests/…`).
pub fn is_test_file(path: &str) -> bool {
    path.split('/').any(|part| part == "tests")
}

/// Whether an attribute line builds its item only for tests: `#[cfg(test)]`,
/// or `#[cfg(all(test, …))]`. An item under `#[cfg(any(test, …))]` is also
/// built outside the tests, so it stays product code.
pub fn is_test_only_cfg(line: &str) -> bool {
    let line = line.trim();
    line == "#[cfg(test)]" || line.starts_with("#[cfg(all(test,")
}

/// The line ranges (1-based, half open) of the items that only the tests
/// build (`#[cfg(test)]`, `#[cfg(all(test, …))]`) in a Rust source: the
/// attribute's line through the closing brace of the item it marks. Braces
/// inside strings, characters and comments are not counted.
pub fn test_ranges(source: &str) -> Vec<Range<u32>> {
    let mut out = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        if !is_test_only_cfg(lines[i]) {
            i += 1;
            continue;
        }
        let start = i;
        // The item the attribute marks opens at the first `{` after it (a
        // `mod tests {`, an `impl`, a `fn`); an item with no body (`use`,
        // `mod tests;`) ends at its `;`.
        let mut depth: i64 = 0;
        let mut opened = false;
        let mut end = None;
        'lines: for (n, line) in lines.iter().enumerate().skip(i + 1) {
            let bytes = line.as_bytes();
            let mut k = 0;
            while k < bytes.len() {
                match bytes[k] {
                    b'/' if bytes.get(k + 1) == Some(&b'/') => break,
                    b'"' => {
                        // A string, raw (`r#"…"#`) or plain. A raw string may
                        // span lines, and this scan does not follow them. The
                        // test modules here keep their strings on one line,
                        // or in plain multi-line strings without braces.
                        let hashes = bytes[..k].iter().rev().take_while(|b| **b == b'#').count();
                        let raw = k > hashes && bytes[k - hashes - 1] == b'r';
                        k += 1;
                        while let Some(&c) = bytes.get(k) {
                            if raw {
                                if c == b'"' && bytes[k + 1..].starts_with(&vec![b'#'; hashes]) {
                                    k += hashes;
                                    break;
                                }
                            } else if c == b'\\' {
                                k += 1;
                            } else if c == b'"' {
                                break;
                            }
                            k += 1;
                        }
                    }
                    b'\'' => {
                        // A character literal (`'{'`, `'\n'`), or a lifetime,
                        // which has no closing quote within a few bytes.
                        if bytes.get(k + 2) == Some(&b'\'') {
                            k += 2;
                        } else if bytes.get(k + 1) == Some(&b'\\')
                            && let Some(close) = bytes[k + 2..].iter().position(|b| *b == b'\'')
                        {
                            k += 2 + close;
                        }
                    }
                    b'{' => {
                        depth += 1;
                        opened = true;
                    }
                    b'}' => {
                        depth -= 1;
                        if opened && depth == 0 {
                            end = Some(n + 1);
                            break 'lines;
                        }
                    }
                    b';' if !opened && depth == 0 => {
                        end = Some(n + 1);
                        break 'lines;
                    }
                    _ => {}
                }
                k += 1;
            }
        }
        let end = end.unwrap_or(lines.len());
        out.push(start as u32 + 1..end as u32 + 1);
        i = end.max(i + 1);
    }
    out
}

/// Take the test code out of a tracefile: the files that are tests, and the
/// lines and functions of `#[cfg(test)]` modules. The modules are found in
/// the sources under `root` (a file that cannot be read keeps its lines).
/// `ranges` keeps the ranges of each file across calls.
pub fn strip_tests(
    root: &Path,
    tracefile: &mut Tracefile,
    ranges: &mut BTreeMap<String, Vec<Range<u32>>>,
) {
    tracefile.files.retain(|path, _| !is_test_file(path));
    for (path, hits) in &mut tracefile.files {
        let ranges = ranges.entry(path.clone()).or_insert_with(|| {
            std::fs::read_to_string(root.join(path))
                .map(|s| test_ranges(&s))
                .unwrap_or_default()
        });
        if ranges.is_empty() {
            continue;
        }
        let in_tests = |line: u32| ranges.iter().any(|r| r.contains(&line));
        hits.lines.retain(|line, _| !in_tests(*line));
        hits.functions.retain(|_, (start, _)| !in_tests(*start));
    }
}

// Why not the CLI or the UI: no command or window runs xtask, and these tests
// need hand-made sources and tracefiles that no real run would produce.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_test_module_is_found_with_braces_in_strings_and_chars_ignored() {
        let src = "fn a() {}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n    #[test]\n    fn t() {\n        let s = \"{\";\n        let c = '{';\n        let r = r#\"}\"#; // }\n        assert_eq!(a(), ());\n    }\n}\n";
        assert_eq!(test_ranges(src), vec![3..14]);
    }

    #[test]
    fn two_modules_and_code_after_them_are_each_their_own_range() {
        let src = "#[cfg(test)]\nmod a {\n}\nfn live() {}\n#[cfg(test)]\nmod b {\n    fn x() { if true { } }\n}\nfn more() {}\n";
        assert_eq!(test_ranges(src), vec![1..4, 5..9]);
    }

    #[test]
    fn test_files_are_any_path_with_a_tests_folder() {
        assert!(is_test_file("tests/ui-blackbox/src/lib.rs"));
        assert!(is_test_file("crates/loveletter-cli/tests/cli/cli.rs"));
        assert!(!is_test_file("crates/loveletter-font/src/tests_data.rs"));
        assert!(!is_test_file("xtask/src/test_code.rs"));
    }

    #[test]
    fn stripping_drops_test_files_and_test_lines() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("crates/a/src")).unwrap();
        std::fs::write(
            dir.path().join("crates/a/src/lib.rs"),
            "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() {}\n}\n",
        )
        .unwrap();
        let lcov = "SF:/w/crates/a/src/lib.rs\nFN:1,a\nFNDA:1,a\nFN:4,t\nFNDA:1,t\nDA:1,1\nDA:4,1\nend_of_record\n\
            SF:/w/crates/a/tests/it.rs\nDA:1,1\nend_of_record\n";
        let mut t = Tracefile::parse(lcov, "/w");
        let mut memo = BTreeMap::new();
        strip_tests(dir.path(), &mut t, &mut memo);
        assert_eq!(t.files.len(), 1);
        let hits = &t.files["crates/a/src/lib.rs"];
        assert_eq!(hits.lines.keys().copied().collect::<Vec<_>>(), vec![1]);
        assert_eq!(
            hits.functions.keys().cloned().collect::<Vec<_>>(),
            vec!["a"]
        );
    }
}
