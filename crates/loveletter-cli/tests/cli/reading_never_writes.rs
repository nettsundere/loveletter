//! CLI e2e: opening a font never writes it. When the CLI reads a font that
//! an older build saved, it upgrades the font in memory. It writes the
//! upgrade only with the next real change, as a separate entry (actor
//! `loveletter`) just before that change. The apps open fonts through the
//! same session, so the blackbox UI layer could add only a window that
//! showed the same font.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use assert_cmd::Command;
use serde_json::Value;

fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"))
        .path()
}

fn loveletter() -> Command {
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config_dir());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

/// Every file of the font and of its history, with its bytes and the time
/// that it was last written.
fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>, SystemTime)> {
    fn walk(p: &Path, out: &mut Vec<(PathBuf, Vec<u8>, SystemTime)>) {
        for e in std::fs::read_dir(p).unwrap() {
            let e = e.unwrap().path();
            if e.is_dir() {
                walk(&e, out);
            } else {
                let modified = std::fs::metadata(&e).unwrap().modified().unwrap();
                out.push((e.clone(), std::fs::read(&e).unwrap(), modified));
            }
        }
    }
    let mut v = Vec::new();
    walk(&dir.join("Demo-Regular.ufo"), &mut v);
    for name in ["history.jsonl", "cursor"] {
        let path = dir.join(".loveletter").join(name);
        if path.exists() {
            let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
            v.push((path.clone(), std::fs::read(&path).unwrap(), modified));
        }
    }
    v.push((
        dir.join("Demo.designspace"),
        std::fs::read(dir.join("Demo.designspace")).unwrap(),
        std::fs::metadata(dir.join("Demo.designspace"))
            .unwrap()
            .modified()
            .unwrap(),
    ));
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

/// A latin font as an older build left it: every curve is a run of lines,
/// and the font's lib does not record that its outlines are curves.
fn font_an_older_build_saved() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Demo", "--style", "Regular"])
        .args(["--template", "latin-basic"])
        .assert()
        .success();
    let ds = dir.path().join("Demo.designspace");
    ok(&ds, &["glyph", "derive", "--all"]);
    ok(&ds, &["glyph", "bake", "x"]);
    let ufo = dir.path().join("Demo-Regular.ufo");
    for entry in std::fs::read_dir(ufo.join("glyphs")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|x| x != "glif") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: String = text
            .lines()
            .filter(|l| !(l.trim_start().starts_with("<point ") && !l.contains("type=")))
            .map(|l| {
                l.replace("type=\"curve\"", "type=\"line\"")
                    .replace("type=\"qcurve\"", "type=\"line\"")
                    + "\n"
            })
            .collect();
        std::fs::write(&path, lines).unwrap();
    }
    let lib_path = ufo.join("lib.plist");
    let lib = std::fs::read_to_string(&lib_path).unwrap();
    let old = lib.replacen("\t\t<key>outlines_as_curves</key>\n\t\t<true/>\n", "", 1);
    assert_ne!(old, lib, "the font lib's shape changed; update this test");
    std::fs::write(&lib_path, old).unwrap();
    (dir, ds)
}

fn glif(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(
        dir.join("Demo-Regular.ufo")
            .join("glyphs")
            .join(format!("{name}.glif")),
    )
    .unwrap()
}

fn lib_owes_curves(dir: &Path) -> bool {
    !std::fs::read_to_string(dir.join("Demo-Regular.ufo").join("lib.plist"))
        .unwrap()
        .contains("<key>outlines_as_curves</key>")
}

fn shows_curves(ds: &Path, name: &str) -> bool {
    ok(ds, &["glyph", "show", name])["glyph"]["outline"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["path"].as_str().unwrap().contains('C'))
}

fn entries(ds: &Path) -> Vec<Value> {
    ok(ds, &["history"])["entries"].as_array().unwrap().clone()
}

fn ids(ds: &Path, applied: bool, n: usize) -> Vec<String> {
    let mut all: Vec<Value> = entries(ds)
        .into_iter()
        .filter(|e| e["applied"] == applied)
        .collect();
    if !applied {
        all.reverse();
    }
    all.iter().take(n).map(|e| e["id"].to_string()).collect()
}

fn step(ds: &Path, verb: &str, ids: &[String]) {
    let mut args = vec![verb];
    for id in ids {
        args.extend(["--id", id.as_str()]);
    }
    ok(ds, &args);
}

#[test]
fn reading_a_font_an_older_build_saved_changes_none_of_its_files() {
    let (dir, ds) = font_an_older_build_saved();
    let stored = files(dir.path());
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let png = out.join("o.png");
    let line = out.join("line.png");
    let ttf = out.join("Demo.ttf");
    let sheets = out.join("sheets");
    let reads: Vec<Vec<&str>> = vec![
        vec!["font", "info"],
        vec!["font", "features"],
        vec!["font", "locales"],
        vec!["font", "styles"],
        vec!["font", "masters"],
        vec!["font", "mark", "list"],
        vec!["font", "measure"],
        vec!["font", "qualities"],
        vec!["font", "score"],
        vec!["font", "coverage"],
        vec!["font", "rhythm", "hamburgefonstiv"],
        vec!["font", "review"],
        vec!["font", "suggest"],
        vec!["font", "pen", "advice"],
        vec!["font", "build", "--out", ttf.to_str().unwrap()],
        vec!["glyph", "list"],
        vec!["glyph", "show", "o"],
        vec!["glyph", "show", "--all"],
        vec!["glyph", "measure", "o"],
        vec!["glyph", "review", "o"],
        vec!["glyph", "plugs", "o"],
        vec!["kern", "list"],
        vec!["kern", "get", "a", "v"],
        vec!["kern", "voice", "show"],
        vec!["group", "list"],
        vec!["note", "list"],
        vec!["render", "glyph", "o", "--out", png.to_str().unwrap()],
        vec!["render", "text", "avoe", "--out", line.to_str().unwrap()],
        vec!["layout", "avoe"],
        vec![
            "font",
            "reading",
            "sheets",
            "avoe",
            "--out",
            sheets.to_str().unwrap(),
        ],
        vec!["shape", "avoe"],
        vec!["check"],
        vec!["prompt"],
        vec!["history"],
    ];
    for args in &reads {
        ok(&ds, args);
        assert!(
            files(dir.path()) == stored,
            "`{}` wrote the font or its history",
            args.join(" ")
        );
    }
    // The CLI read the upgraded font: its letters are curves.
    assert!(shows_curves(&ds, "o"), "a round letter reads as curves");
    assert!(!shows_curves(&ds, "x"), "a baked glyph keeps its outline");
    assert!(!glif(dir.path(), "o").contains("type=\"curve\""));
    assert_eq!(entries(&ds).len(), 2, "no entry for reading");
}

#[test]
fn the_next_change_writes_the_upgrade_once_as_its_own_entry_and_undo_takes_it_back() {
    let (dir, ds) = font_an_older_build_saved();
    let as_lines = files(dir.path());

    // Undo and redo step through the history as stored. The upgrade is still
    // not written, and the font's lib still records that it is owed.
    let latest = ids(&ds, true, 1);
    step(&ds, "undo", &latest);
    assert!(lib_owes_curves(dir.path()));
    assert!(!glif(dir.path(), "o").contains("type=\"curve\""));
    step(&ds, "redo", &latest);
    assert!(lib_owes_curves(dir.path()));
    assert_eq!(entries(&ds).len(), 2);

    // The next change writes the upgrade, as an entry just before its own.
    ok(&ds, &["note", "add", "--glyph", "o", "--text", "rounder o"]);
    let history = entries(&ds);
    assert_eq!(history.len(), 4, "{history:?}");
    assert_eq!(history[0]["actor"], "cli");
    assert_eq!(history[1]["actor"], "loveletter");
    assert_eq!(
        history[1]["summary"], "upgrade: outlines refitted as curves",
        "{history:?}"
    );
    assert!(!lib_owes_curves(dir.path()));
    let o = glif(dir.path(), "o");
    assert!(o.contains("type=\"curve\""), "the curves are saved");
    assert!(
        o.matches("<point ").count() < 60,
        "a few points, not hundreds"
    );
    assert!(!glif(dir.path(), "x").contains("type=\"curve\""));

    // The upgrade is written only once.
    ok(
        &ds,
        &["note", "add", "--glyph", "n", "--text", "and a wider n"],
    );
    assert_eq!(entries(&ds).len(), 5);

    // Undoing the two notes and the upgrade restores every line.
    step(&ds, "undo", &ids(&ds, true, 3));
    let glyphs = |files: &[(PathBuf, Vec<u8>, SystemTime)]| {
        files
            .iter()
            .filter(|(p, _, _)| p.extension().is_some_and(|x| x == "glif"))
            .map(|(p, bytes, _)| {
                // The build reads anchors off the ink, so they move with the
                // outline, which this test rewrote by hand.
                let kept: String = String::from_utf8_lossy(bytes)
                    .lines()
                    .filter(|l| !l.contains("identifier=\"loveletter.ink."))
                    .map(|l| format!("{l}\n"))
                    .collect();
                (p.clone(), kept)
            })
            .collect::<Vec<_>>()
    };
    assert!(
        glyphs(&files(dir.path())) == glyphs(&as_lines),
        "undo restores every glyph as it was stored"
    );
    assert!(!shows_curves(&ds, "o"));
}
