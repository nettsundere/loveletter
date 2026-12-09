//! CLI blackbox tests: a change writes the files that it moved and no other
//! files, and undo writes the restored glyphs back byte for byte. The history
//! also keeps a record of its line boundaries beside it, so that the next
//! change appends without reading it. This test sits below the UI layer
//! because the accessibility tree does not show which files a save touched.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn new_font(dir: &Path) -> PathBuf {
    loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Demo", "--template", "latin-basic"])
        .assert()
        .success();
    dir.join("Demo.designspace")
}

/// Run a change with the timing lines on, and return the reply and the stderr lines.
fn change(font: &Path, args: &[&str]) -> (Value, String) {
    let out = loveletter()
        .env("LOVELETTER_TIMING", "1")
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    (
        v["result"].clone(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn ok(font: &Path, args: &[&str]) -> Value {
    change(font, args).0
}

/// Every file of the package, by its path in the package, with the time it
/// was last written and its length.
fn stamps(ufo: &Path) -> BTreeMap<PathBuf, (SystemTime, u64)> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, (SystemTime, u64)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let meta = std::fs::metadata(&path).unwrap();
                out.insert(
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    (meta.modified().unwrap(), meta.len()),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(ufo, ufo, &mut out);
    out
}

/// Every file of the package, by its path in the package, with its bytes.
fn bytes(ufo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    stamps(ufo)
        .into_keys()
        .map(|p| {
            let bytes = std::fs::read(ufo.join(&p)).unwrap();
            (p, bytes)
        })
        .collect()
}

/// The files written since `before`.
fn moved(
    before: &BTreeMap<PathBuf, (SystemTime, u64)>,
    after: &BTreeMap<PathBuf, (SystemTime, u64)>,
) -> Vec<PathBuf> {
    after
        .iter()
        .filter(|(path, stamp)| before.get(*path) != Some(*stamp))
        .map(|(path, _)| path.clone())
        .collect()
}

/// What the timing line of the save reports that it compared and wrote:
/// `(k of n glyphs, m written)`.
fn compared_and_written(stderr: &str) -> (usize, usize, usize) {
    let line = stderr
        .lines()
        .find(|l| l.contains("compare each with its file"))
        .unwrap_or_else(|| panic!("no timing line for the glyph files in:\n{stderr}"));
    let inside = line.rsplit_once('(').unwrap().1.trim_end_matches(')');
    let (compared, written) = inside.split_once(" glyphs, ").unwrap();
    let (k, n) = compared.split_once(" of ").unwrap();
    let m = written.trim_end_matches(" written");
    (k.parse().unwrap(), n.parse().unwrap(), m.parse().unwrap())
}

#[test]
fn a_change_writes_the_files_it_moved_and_undo_writes_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path());
    let ufo = dir.path().join("Demo-Regular.ufo");
    let untouched = bytes(&ufo);
    let before = stamps(&ufo);

    let (_, stderr) = change(&font, &["glyph", "set-advance", "a", "--advance", "613"]);
    let (compared, all, written) = compared_and_written(&stderr);
    assert!(all > 100, "the template has {all} glyphs");
    // The letter and the glyphs drawn on it are compared, not the rest of the
    // font. What was written is exactly what moved on disk: the file of the
    // letter, the files of the accented letters that take its advance, and
    // none of the font's own files.
    assert!(compared < all / 4, "{compared} of {all} glyphs compared");
    let after = stamps(&ufo);
    let changed = moved(&before, &after);
    assert_eq!(changed.len(), written, "{changed:?}");
    assert!(
        changed.contains(&PathBuf::from("glyphs/a.glif")),
        "{changed:?}"
    );
    assert!(
        changed.iter().all(|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            p.starts_with("glyphs") && name.starts_with('a') && name.ends_with(".glif")
        }),
        "{changed:?}"
    );
    // The history kept its line boundaries for the next change.
    assert!(
        dir.path()
            .join(".loveletter")
            .join("history.lines")
            .exists()
    );

    // Undo writes the restored glyphs back, byte for byte, and nothing else.
    let history = ok(&font, &["history"]);
    let id = history["entries"][0]["id"].to_string();
    let (_, stderr) = change(&font, &["undo", "--id", &id]);
    assert_eq!(compared_and_written(&stderr).2, written);
    assert_eq!(moved(&after, &stamps(&ufo)), changed);
    assert_eq!(bytes(&ufo), untouched);
}
