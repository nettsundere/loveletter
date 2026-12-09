//! CLI e2e: `font reading sheets` writes shuffled, numbered sheets of the
//! font's characters and of a reference font's, with a key beside them, and
//! `font reading score` scores a reader's answers against that key. A fault
//! is a character read right in the reference and wrong in the font. The
//! reference is a font that the test builds, named by its file, so the test
//! never reads this machine's installed fonts.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd.env("LOVELETTER_INSTALLED_FONTS", config.path());
    cmd
}

fn run(font: Option<&Path>, args: &[&str]) -> Value {
    let mut cmd = loveletter();
    if let Some(font) = font {
        cmd.arg("--font").arg(font);
    }
    let out = cmd.args(args).output().unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: Option<&Path>, args: &[&str]) -> Value {
    let v = run(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// The rows of one set, as the key gives them.
fn rows(key: &Value, role: &str) -> Vec<String> {
    key["sets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["role"] == role)
        .unwrap()["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap().to_owned())
        .collect()
}

fn latin_font(dir: &Path, family: &str) -> PathBuf {
    crate::fixtures::font_into(
        &dir.join(family),
        &["--family", family, "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

fn str_of(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn a_fault_is_a_character_read_right_in_the_reference_and_wrong_in_the_font() {
    let dir = tempfile::tempdir().unwrap();
    let reference_source = latin_font(dir.path(), "Reference");
    let reference = dir.path().join("Reference-Regular.ttf");
    ok(
        Some(&reference_source),
        &["font", "build", "--out", str_of(&reference)],
    );
    let ds = latin_font(dir.path(), "Demo");
    let out = dir.path().join("sheets");
    let asked = "abcdefghijklmnopqrstuvwxyz0123456789你";

    let sheets = ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            asked,
            "--against",
            str_of(&reference),
            "--out",
            str_of(&out),
            "--seed",
            "5",
        ],
    );
    // The font does not draw 你, so it is left out; 36 characters stay, on
    // four rows of each set.
    assert_eq!(sheets["characters"], 36, "{sheets}");
    assert_eq!(sheets["not_drawn"], "你", "{sheets}");
    assert_eq!(sheets["no_reference"], "", "{sheets}");
    let sets = sheets["sets"].as_array().unwrap();
    assert_eq!(sets.len(), 2, "{sheets}");
    for (set, folder) in sets.iter().zip(["a", "b"]) {
        assert_eq!(set["folder"], folder);
        assert_eq!(set["rows"], 4);
        let sheet = PathBuf::from(set["sheets"][0].as_str().unwrap());
        assert_eq!(sheet, out.join(folder).join("sheet-01.png"));
        assert!(std::fs::read(&sheet).unwrap().starts_with(b"\x89PNG"));
    }
    assert!(sheets["reader_brief"].as_str().unwrap().contains("by eye"));
    assert!(
        sheets["next_step"]
            .as_str()
            .unwrap()
            .contains("font reading score"),
        "{sheets}"
    );

    // The key holds each character once per set, in two different orders.
    let key: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("key.json")).unwrap()).unwrap();
    let ours = rows(&key, "font");
    let theirs = rows(&key, "reference");
    assert_ne!(ours, theirs);
    let mut a: Vec<char> = ours.concat().chars().collect();
    let mut b: Vec<char> = theirs.concat().chars().collect();
    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b);
    assert_eq!(a.len(), 36);

    // The reader misreads the first character of the font's first row and
    // reads the reference right. Its answers come untidy: a row word, spaces
    // between characters, commas, an extra character in the font's third
    // row, and a character skipped in the middle of the reference's fourth.
    let misread = ours[0].chars().next().unwrap();
    let mut font_answers = String::new();
    for (i, row) in ours.iter().enumerate() {
        let row = match i {
            0 => format!("?{}", &row[misread.len_utf8()..]),
            2 => format!("{}!{}", &row[..4], &row[4..]),
            _ => row.clone(),
        };
        let spaced: Vec<String> = row.chars().map(String::from).collect();
        font_answers.push_str(&format!("Row {}: {}\n", i + 1, spaced.join(", ")));
    }
    let reference_answers: String = theirs
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let row = if i == 3 {
                format!("{}{}", &row[..2], &row[3..])
            } else {
                row.clone()
            };
            format!("{}\t{row}\n", i + 1)
        })
        .collect();
    let font_file = dir.path().join("font.txt");
    let reference_file = dir.path().join("reference.txt");
    std::fs::write(&font_file, font_answers).unwrap();
    std::fs::write(&reference_file, reference_answers).unwrap();

    let score = ok(
        None,
        &[
            "font",
            "reading",
            "score",
            str_of(&out),
            "--font-answers",
            str_of(&font_file),
            "--reference-answers",
            str_of(&reference_file),
        ],
    );
    assert_eq!(score["font"]["read_wrong"], 1, "{score}");
    assert_eq!(score["font"]["answered"], 36, "{score}");
    let extra = &score["font"]["uneven_rows"][0];
    assert!(
        extra["row"] == 3 && extra["extra"] == serde_json::json!(["!"]),
        "{score}"
    );
    // The skipped character costs only itself: the rest of the row still
    // reads right after it.
    let dropped = theirs[3].chars().nth(2).unwrap().to_string();
    let short = &score["reference"]["uneven_rows"][0];
    assert!(
        short["row"] == 4 && short["skipped"] == serde_json::json!([dropped]),
        "{score}"
    );
    assert_eq!(score["reference"]["read_wrong"], 1, "{score}");
    let faults = score["comparison"]["faults"].as_array().unwrap();
    assert_eq!(faults.len(), 1, "{score}");
    assert_eq!(faults[0]["char"], misread.to_string());
    assert_eq!(faults[0]["read_as"], "?");
    // The character skipped in the reference was read right in the font: it
    // is the reverse of a fault.
    let reverse = score["comparison"]["reverse"].as_array().unwrap();
    assert!(
        reverse.len() == 1 && reverse[0]["char"] == dropped && reverse[0]["read_as"].is_null(),
        "{score}"
    );
    assert!(
        score["next_step"]
            .as_str()
            .unwrap()
            .contains(&format!("glyph show {misread}")),
        "{score}"
    );
}

#[test]
fn sheets_without_a_reference_cannot_score_a_reference() {
    let dir = tempfile::tempdir().unwrap();
    let ds = latin_font(dir.path(), "Demo");
    let out = dir.path().join("sheets");
    let sheets = ok(
        Some(&ds),
        &["font", "reading", "sheets", "noise", "--out", str_of(&out)],
    );
    assert_eq!(sheets["characters"], 5, "{sheets}");
    assert_eq!(sheets["sets"].as_array().unwrap().len(), 1, "{sheets}");
    let answers = dir.path().join("answers.txt");
    std::fs::write(&answers, "1 nose\n").unwrap();
    let v = run(
        None,
        &[
            "font",
            "reading",
            "score",
            str_of(&out),
            "--reference-answers",
            str_of(&answers),
        ],
    );
    assert_eq!(v["error"]["code"], "validation", "{v}");
    assert!(v["error"]["hint"].as_str().unwrap().contains("--against"));

    // Asked for nothing to read, the command says what to name.
    let v = run(
        Some(&ds),
        &["font", "reading", "sheets", "--out", str_of(&out)],
    );
    assert_eq!(v["error"]["code"], "usage", "{v}");
}

#[test]
fn a_control_read_of_the_reference_scores_beside_a_first_read_of_the_font() {
    let dir = tempfile::tempdir().unwrap();
    let reference_source = latin_font(dir.path(), "Reference");
    let reference = dir.path().join("Reference-Regular.ttf");
    ok(
        Some(&reference_source),
        &["font", "build", "--out", str_of(&reference)],
    );
    let ds = latin_font(dir.path(), "Demo");

    // The first read sets the font alone.
    let first = dir.path().join("first");
    let sheets = ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            "abcdefghijklmnopqrst",
            "--out",
            str_of(&first),
        ],
    );
    let brief = sheets["reader_brief"].as_str().unwrap();
    assert!(
        brief.contains("in the form that the sheet shows"),
        "{sheets}"
    );
    let key: Value =
        serde_json::from_str(&std::fs::read_to_string(first.join("key.json")).unwrap()).unwrap();
    let ours = rows(&key, "font");
    assert_eq!(ours.len(), 2);

    // Two readers share the rows, each in a file. The second misreads the
    // first character of row 2.
    let misread = ours[1].chars().next().unwrap();
    let reader1 = dir.path().join("reader1.txt");
    let reader2 = dir.path().join("reader2.txt");
    std::fs::write(&reader1, format!("1\t{}\n", ours[0])).unwrap();
    std::fs::write(
        &reader2,
        format!("2\t?{}\n", &ours[1][misread.len_utf8()..]),
    )
    .unwrap();

    // Several files go after one flag, with the folder before or after them.
    for args in [
        vec![
            str_of(&first),
            "--font-answers",
            str_of(&reader1),
            str_of(&reader2),
        ],
        vec![
            "--font-answers",
            str_of(&reader1),
            str_of(&reader2),
            "--",
            str_of(&first),
        ],
        vec![
            str_of(&first),
            "--font-answers",
            str_of(&reader1),
            "--font-answers",
            str_of(&reader2),
        ],
    ] {
        let mut all = vec!["font", "reading", "score"];
        all.extend(args);
        let score = ok(None, &all);
        assert_eq!(score["font"]["answered"], 20, "{score}");
        assert_eq!(score["font"]["read_wrong"], 1, "{score}");
    }

    // With misreadings and no reference, the next step gives the control
    // read's commands: both sets of the misread characters, on sheets of the
    // same size, scored on their own.
    let score = ok(
        None,
        &[
            "font",
            "reading",
            "score",
            str_of(&first),
            "--font-answers",
            str_of(&reader1),
            str_of(&reader2),
        ],
    );
    let next = score["next_step"].as_str().unwrap();
    let control = dir.path().join("first-control");
    assert!(
        next.contains(&format!(
            "font reading sheets \"{misread}\" --against <reference font> --size 64 --out {}`",
            control.display()
        )),
        "{score}"
    );
    assert!(
        next.contains(&format!(
            "font reading score {} --font-answers <file for a> --reference-answers <file for b>",
            control.display(),
        )),
        "{score}"
    );
    assert!(!next.contains("--reference-only"), "{score}");
    assert!(score.get("conditions").is_none(), "{score}");

    // A control read over the first read's folder would replace its key.
    let asked = format!("{misread}xyz");
    let v = run(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            &asked,
            "--against",
            str_of(&reference),
            "--reference-only",
            "--out",
            str_of(&first),
        ],
    );
    assert_eq!(v["error"]["code"], "validation", "{v}");
    assert!(first.join("key.json").exists());

    // The control read writes the reference's set alone.
    let sheets = ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            &asked,
            "--against",
            str_of(&reference),
            "--reference-only",
            "--out",
            str_of(&control),
        ],
    );
    let sets = sheets["sets"].as_array().unwrap();
    assert!(
        sets.len() == 1 && sets[0]["role"] == "reference" && sets[0]["folder"] == "b",
        "{sheets}"
    );
    assert!(!control.join("a").exists());
    let key: Value =
        serde_json::from_str(&std::fs::read_to_string(control.join("key.json")).unwrap()).unwrap();
    assert_eq!(key["sets"].as_array().unwrap().len(), 1, "{key}");
    let theirs = rows(&key, "reference");
    let control_answers = dir.path().join("control.txt");
    std::fs::write(&control_answers, format!("1\t{}\n", theirs[0])).unwrap();

    // Both folders scored together: the misread character, read right in
    // the reference, is a fault of the font.
    let score = ok(
        None,
        &[
            "font",
            "reading",
            "score",
            str_of(&first),
            str_of(&control),
            "--font-answers",
            str_of(&reader1),
            str_of(&reader2),
            "--reference-answers",
            str_of(&control_answers),
        ],
    );
    assert_eq!(score["keys"].as_array().unwrap().len(), 2, "{score}");
    // x, y and z are not in the first read, so only the misread character
    // is compared.
    assert_eq!(score["comparison"]["characters"], 1, "{score}");
    let faults = score["comparison"]["faults"].as_array().unwrap();
    assert!(
        faults.len() == 1 && faults[0]["char"] == misread.to_string(),
        "{score}"
    );
    // The reference's one short row was read apart from the font's two, so
    // the reply says that the conditions differ, and how to read both fairly.
    let conditions = score["conditions"].as_str().unwrap();
    assert!(
        conditions.contains(
            "the font's set on 1 sheet of 2 rows, and the reference's on 1 sheet of 1 row"
        ),
        "{score}"
    );
    assert!(
        conditions.contains(&format!(
            "font reading sheets \"{misread}\" --against <reference font> --size 64"
        )),
        "{score}"
    );
    assert!(
        score["next_step"]
            .as_str()
            .unwrap()
            .starts_with("The two sets were read under different conditions"),
        "{score}"
    );

    // The fair read: both sets of the same characters, on sheets of the same
    // size, scored on their own. The conditions are alike, so no note.
    let paired = dir.path().join("paired");
    ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            &asked,
            "--against",
            str_of(&reference),
            "--out",
            str_of(&paired),
        ],
    );
    let key: Value =
        serde_json::from_str(&std::fs::read_to_string(paired.join("key.json")).unwrap()).unwrap();
    let (ours, theirs) = (rows(&key, "font"), rows(&key, "reference"));
    let (a, b) = (
        dir.path().join("paired-a.txt"),
        dir.path().join("paired-b.txt"),
    );
    std::fs::write(&a, format!("1\t{}\n", ours[0])).unwrap();
    std::fs::write(&b, format!("1\t{}\n", theirs[0])).unwrap();
    let score = ok(
        None,
        &[
            "font",
            "reading",
            "score",
            str_of(&paired),
            "--font-answers",
            str_of(&a),
            "--reference-answers",
            str_of(&b),
        ],
    );
    assert_eq!(score["comparison"]["characters"], 4, "{score}");
    assert!(score.get("conditions").is_none(), "{score}");

    // Two folders that both hold the font's set are refused.
    let v = run(
        None,
        &[
            "font",
            "reading",
            "score",
            str_of(&first),
            str_of(&first),
            "--font-answers",
            str_of(&reader1),
        ],
    );
    assert_eq!(v["error"]["code"], "validation", "{v}");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("one folder per set")
    );
}

/// Every file under `dir` with its length and modification time, to show
/// that a command wrote nothing there.
fn files_in(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut all = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap().flatten() {
            let meta = entry.metadata().unwrap();
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                all.push((entry.path(), meta.len(), meta.modified().unwrap()));
            }
        }
    }
    all.sort();
    all
}

/// The set of `role` in a reply or a key.
fn set_of<'v>(v: &'v Value, role: &str) -> &'v Value {
    v["sets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["role"] == role)
        .unwrap()
}

#[test]
fn a_read_before_and_after_a_change_sets_the_reference_in_the_font_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let ds = latin_font(&dir.path().join("after"), "Demo");
    let copy = latin_font(&dir.path().join("before"), "Demo");
    // The change: o is drawn again as a smaller ring.
    ok(
        Some(&ds),
        &[
            "glyph",
            "set-skeleton",
            "o",
            "--strokes",
            r#"[{"id":"bowl","role":"bowl","skeleton":"arc(250,250,120,120,0,360)"}]"#,
        ],
    );
    let asked = "abcdefghijklmnopqrst";
    let untouched = files_in(copy.parent().unwrap());

    // The copy kept before the change is the reference.
    let out = dir.path().join("against");
    let sheets = ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            asked,
            "--against",
            str_of(&copy),
            "--out",
            str_of(&out),
        ],
    );
    assert_eq!(sheets["characters"], 20, "{sheets}");
    let reference = &sheets["references"][0];
    assert!(
        reference["style"] == "Regular" && reference["characters"] == 20,
        "{sheets}"
    );
    // Reading the copy took no lock and wrote nothing into it.
    assert_eq!(files_in(copy.parent().unwrap()), untouched);

    // The key names each set's font by its path and style; the folders stay
    // neutral.
    let key: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("key.json")).unwrap()).unwrap();
    let font = &set_of(&key, "font")["fonts"][0];
    assert!(
        font["kind"] == "loveletter"
            && font["path"] == str_of(&ds)
            && font["style"] == "Regular"
            && set_of(&key, "font")["folder"] == "a",
        "{key}"
    );
    let before = &set_of(&key, "reference")["fonts"][0];
    assert!(
        before["kind"] == "loveletter"
            && before["path"] == str_of(&copy)
            && before["style"] == "Regular"
            && set_of(&key, "reference")["folder"] == "b",
        "{key}"
    );

    // The font one change ago draws the same reference set as the copy.
    let history = dir.path().join("history");
    let sheets = ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            asked,
            "--before",
            "1",
            "--out",
            str_of(&history),
        ],
    );
    assert!(
        sheets["references"][0]["changes_back"] == 1
            && set_of(&sheets, "reference")["fonts"][0]["changes_back"] == 1,
        "{sheets}"
    );
    let sheet =
        |root: &Path, folder: &str| std::fs::read(root.join(folder).join("sheet-01.png")).unwrap();
    assert!(
        sheet(&out, "b") == sheet(&history, "b"),
        "the copy and the font one change ago draw the same sheet"
    );
    // Named the other way round, the changed font is the reference: its
    // sheet in the same order shows the new o.
    let reversed = dir.path().join("reversed");
    ok(
        Some(&copy),
        &[
            "font",
            "reading",
            "sheets",
            asked,
            "--against",
            str_of(&ds),
            "--out",
            str_of(&reversed),
        ],
    );
    assert!(
        sheet(&reversed, "b") != sheet(&out, "b"),
        "the changed o shows on the sheet"
    );

    // The reader misreads o after the change and reads it right before:
    // the score reads as before and after.
    let ours = rows(&key, "font");
    let theirs = rows(&key, "reference");
    let wrong: Vec<String> = ours.iter().map(|row| row.replace('o', "c")).collect();
    let font_file = dir.path().join("after.txt");
    let reference_file = dir.path().join("before.txt");
    let lines = |rows: &[String]| -> String {
        rows.iter()
            .enumerate()
            .map(|(i, row)| format!("{}\t{row}\n", i + 1))
            .collect()
    };
    std::fs::write(&font_file, lines(&wrong)).unwrap();
    std::fs::write(&reference_file, lines(&theirs)).unwrap();
    let score = ok(
        None,
        &[
            "font",
            "reading",
            "score",
            str_of(&out),
            "--font-answers",
            str_of(&font_file),
            "--reference-answers",
            str_of(&reference_file),
        ],
    );
    let versions = &score["comparison"]["before_after"];
    assert!(versions["worse"] == 1 && versions["better"] == 0, "{score}");
    assert!(
        versions["before"].as_str().unwrap().contains(str_of(&copy))
            && versions["after"].as_str().unwrap().contains(str_of(&ds)),
        "{score}"
    );
    assert_eq!(score["comparison"]["faults"][0]["char"], "o", "{score}");
    assert!(
        score["next_step"]
            .as_str()
            .unwrap()
            .contains("made 1 of the characters harder to read"),
        "{score}"
    );

    // A style that the copy does not have is refused, with its styles named.
    let v = run(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            asked,
            "--against",
            str_of(&copy),
            "--against-style",
            "Bold",
            "--out",
            str_of(&dir.path().join("bold")),
        ],
    );
    assert_eq!(v["error"]["code"], "not_found", "{v}");
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("Regular"),
        "{v}"
    );
}

/// What the stand-in reader does besides answering.
#[derive(Clone, Copy)]
enum Quirk {
    /// It answers every sheet.
    None,
    /// It fails the first time that loveletter calls it, whichever sheet
    /// that is. loveletter reads several sheets at once, and only one
    /// `mkdir` of the same folder can succeed, so only one try fails.
    FailsOnce,
    /// It never finishes the second sheet.
    HangsOnTheSecondSheet,
}

/// A reader for the tests, as a script of the shell that loveletter starts
/// a reader with: `sh` on Unix, `cmd.exe` on Windows. It does not read the
/// picture: it prints the answers that the test wrote for the sheet into
/// `oracle` (`<oracle>/<set folder>/sheet-01.txt`), after peeking at the
/// key. It also keeps what loveletter gave it on its input, beside those
/// answers. A real reader never sees the key.
#[cfg(unix)]
fn oracle_reader(dir: &Path, quirk: Quirk) -> String {
    let (file, extra) = match quirk {
        Quirk::None => ("reader.sh", ""),
        // The shell creates the file only if none is there (`set -C`), so
        // one reader of those that run side by side wins. `mkdir` did not
        // do it: the mkdir of uutils coreutils, which Ubuntu ships, let
        // two or three racing readers win in 14 of 40 rounds, and the test
        // failed in the Linux container (2026-11-22).
        Quirk::FailsOnce => (
            "reader-fails-once.sh",
            r#"if (set -C; : > "$ORACLE/failed-once") 2>/dev/null; then echo "the model is busy" >&2; exit 3; fi"#,
        ),
        Quirk::HangsOnTheSecondSheet => (
            "reader-hangs.sh",
            r#"if [ "$name" = sheet-02 ]; then sleep 30; fi"#,
        ),
    };
    let script = dir.join(file);
    std::fs::write(
        &script,
        format!(
            r#"set -e
set_folder=$(basename "$(dirname "$LOVELETTER_SHEET")")
name=$(basename "$LOVELETTER_SHEET" .png)
cat > "$ORACLE/$set_folder/$name.input"
{extra}
cat "$ORACLE/$set_folder/$name.txt"
"#
        ),
    )
    .unwrap();
    format!("sh '{}'", script.display())
}

/// The same reader as a batch file. `findstr "^"` copies the input, `type`
/// prints a file's bytes as they are, and `ping` waits where `sleep` would:
/// `timeout` refuses an input that is not a console.
#[cfg(windows)]
fn oracle_reader(dir: &Path, quirk: Quirk) -> String {
    let (file, extra) = match quirk {
        Quirk::None => ("reader.cmd", ""),
        Quirk::FailsOnce => (
            "reader-fails-once.cmd",
            r#"mkdir "%ORACLE%\failed-once" 2>nul && (echo the model is busy 1>&2 & exit /b 3)"#,
        ),
        Quirk::HangsOnTheSecondSheet => (
            "reader-hangs.cmd",
            r#"if "%name%"=="sheet-02" ping -n 31 127.0.0.1 >nul"#,
        ),
    };
    let script = dir.join(file);
    std::fs::write(
        &script,
        format!(
            "@echo off\r\n\
             setlocal\r\n\
             for %%I in (\"%LOVELETTER_SHEET%\") do set \"name=%%~nI\"\r\n\
             for %%I in (\"%LOVELETTER_SHEET%\") do for %%J in (\"%%~dpI.\") do set \"set_folder=%%~nxJ\"\r\n\
             findstr \"^\" > \"%ORACLE%\\%set_folder%\\%name%.input\"\r\n\
             {extra}\r\n\
             type \"%ORACLE%\\%set_folder%\\%name%.txt\"\r\n"
        ),
    )
    .unwrap();
    format!("call \"{}\"", script.display())
}

/// Write the oracle's answers for every sheet of the set in `folder`: each
/// sheet's rows, numbered, with `wrong` read in place of its characters.
fn write_oracle(oracle: &Path, key: &Value, role: &str, wrong: &[(char, char)]) {
    let set = set_of(key, role);
    let folder = set["folder"].as_str().unwrap();
    let rows: Vec<String> = set["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap().to_owned())
        .collect();
    std::fs::create_dir_all(oracle.join(folder)).unwrap();
    for (page, chunk) in rows.chunks(8).enumerate() {
        let text: String = chunk
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let read: String = row
                    .chars()
                    .map(|c| wrong.iter().find(|(w, _)| *w == c).map_or(c, |(_, r)| *r))
                    .collect();
                format!("{}\t{read}\n", page * 8 + i + 1)
            })
            .collect();
        std::fs::write(
            oracle
                .join(folder)
                .join(format!("sheet-{:02}.txt", page + 1)),
            text,
        )
        .unwrap();
    }
}

fn read_key(out: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(out.join("key.json")).unwrap()).unwrap()
}

/// Run `font reading read` with the oracle in the environment.
fn read_sheets(oracle: &Path, args: &[&str]) -> Value {
    let mut cmd = loveletter();
    cmd.env("ORACLE", oracle);
    let out = cmd
        .args(["font", "reading", "read"])
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

#[test]
fn a_named_reader_reads_every_sheet_saves_its_answers_and_the_score_follows() {
    let dir = tempfile::tempdir().unwrap();
    let ds = latin_font(&dir.path().join("font"), "Demo");
    let copy = latin_font(&dir.path().join("copy"), "Demo");
    // 86 characters: two sheets of the font's set and two of the reference's.
    let asked =
        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789àáâãäåèéêëìíîïòóôõöùúûü";
    let out = dir.path().join("first");
    ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            asked,
            "--against",
            str_of(&copy),
            "--out",
            str_of(&out),
        ],
    );
    let key = read_key(&out);
    let oracle = dir.path().join("oracle");
    // The reader reads o as c in the font, and the reference right.
    write_oracle(&oracle, &key, "font", &[('o', 'c')]);
    write_oracle(&oracle, &key, "reference", &[]);
    // The reader fails the first time that loveletter calls it, whichever
    // sheet that is, and reads every sheet after that.
    let reader = oracle_reader(dir.path(), Quirk::FailsOnce);
    let v = read_sheets(&oracle, &[str_of(&out), "--reader", &reader]);
    assert!(v["ok"] == true, "{v}");
    let r = &v["result"];
    assert_eq!(r["sheets"], 4, "{r}");
    assert_eq!(r["reader_from"], "given", "{r}");
    let read = r["read"].as_array().unwrap();
    let names: Vec<&str> = read.iter().map(|s| s["sheet"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "a/sheet-01.png",
            "a/sheet-02.png",
            "b/sheet-01.png",
            "b/sheet-02.png"
        ],
        "{r}"
    );
    // The sheet that failed once was read on its second try, and the reply
    // says why the first try failed.
    assert_eq!(read.iter().filter(|s| s["tries"] == 2).count(), 1, "{r}");
    let retried = read.iter().find(|s| s["tries"] == 2).unwrap();
    assert!(
        retried["first_try_failed"]
            .as_str()
            .is_some_and(|why| why.contains("the model is busy")),
        "{retried}"
    );
    assert!(r["failed"].as_array().unwrap().is_empty(), "{r}");
    assert!(
        read[1]["rows"] == "9-9" && read[1]["answered_rows"] == 1,
        "{r}"
    );
    // The reader got the brief and the sheet on its input.
    let input = std::fs::read_to_string(oracle.join("a").join("sheet-02.input")).unwrap();
    assert!(input.contains("by eye"), "{input}");
    assert!(
        input.contains(str_of(&out.join("a").join("sheet-02.png")))
            && input.contains("rows 9 to 9"),
        "{input}"
    );
    // The answers are saved beside the sheets, one file per sheet.
    for sheet in [
        "a/sheet-01.txt",
        "a/sheet-02.txt",
        "b/sheet-01.txt",
        "b/sheet-02.txt",
    ] {
        assert!(out.join("answers").join(sheet).is_file(), "{sheet}");
    }
    // The score is the score of the saved answers: o is the one fault.
    let faults = r["score"]["comparison"]["faults"].as_array().unwrap();
    assert!(faults.len() == 1 && faults[0]["char"] == "o", "{r}");
    let saved = ok(None, &["font", "reading", "score", str_of(&out)]);
    assert_eq!(saved["comparison"], r["score"]["comparison"]);
    // The next step names the same reference again for a second read.
    let next = r["next_step"].as_str().unwrap();
    assert!(
        next.contains(&format!(
            "font reading sheets \"o\" --against \"{}\"",
            str_of(&copy)
        )) && next.contains("--seed 2")
            && next.contains(&format!("font reading score {} ", str_of(&out))),
        "{next}"
    );

    // A second run reads nothing that has answers.
    let v = read_sheets(&oracle, &[str_of(&out), "--reader", &reader]);
    let r = &v["result"];
    assert!(
        r["already_read"] == 4 && r["read"].as_array().unwrap().is_empty(),
        "{v}"
    );
    assert!(
        r["next_step"]
            .as_str()
            .unwrap()
            .starts_with("Every sheet has answers"),
        "{r}"
    );
}

#[test]
fn a_reader_that_hangs_is_stopped_and_the_answers_already_read_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let ds = latin_font(&dir.path().join("font"), "Demo");
    let asked =
        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789àáâãäåèéêëìíîïòóôõöùúûü";
    let out = dir.path().join("sheets");
    let sheets = ok(
        Some(&ds),
        &["font", "reading", "sheets", asked, "--out", str_of(&out)],
    );
    let oracle = dir.path().join("oracle");
    write_oracle(&oracle, &read_key(&out), "font", &[]);
    // The reader never finishes the second sheet.
    let hangs = oracle_reader(dir.path(), Quirk::HangsOnTheSecondSheet);
    let v = read_sheets(
        &oracle,
        &[str_of(&out), "--reader", &hangs, "--timeout", "1"],
    );
    assert!(v["ok"] == true, "{v}");
    let r = &v["result"];
    let failed = r["failed"].as_array().unwrap();
    assert!(
        failed.len() == 1
            && failed[0]["sheet"] == "a/sheet-02.png"
            && failed[0]["tries"] == 2
            && failed[0]["why"]
                .as_str()
                .unwrap()
                .contains("no answer within 1 second,"),
        "{r}"
    );
    // The first sheet's answers are kept and scored.
    assert!(out.join("answers/a/sheet-01.txt").is_file());
    assert!(!out.join("answers/a/sheet-02.txt").exists());
    assert_eq!(r["score"]["font"]["answered"], 80, "{r}");
    assert!(
        r["next_step"]
            .as_str()
            .unwrap()
            .contains("it reads only the sheets that have no answers yet"),
        "{r}"
    );
    // A reader that prints no answer line fails too, with its output quoted.
    // `echo` is a command of both shells that loveletter starts a reader
    // with.
    let v = read_sheets(
        &oracle,
        &[str_of(&out), "--reader", "echo I cannot see a picture."],
    );
    let why = v["result"]["failed"][0]["why"].as_str().unwrap();
    assert!(
        why.contains("no answer for rows 9 to 9") && why.contains("I cannot see a picture."),
        "{v}"
    );

    // Run again with a reader that works: only the missing sheet is read.
    let works = oracle_reader(dir.path(), Quirk::None);
    let v = read_sheets(&oracle, &[str_of(&out), "--reader", &works]);
    let r = &v["result"];
    assert!(
        r["already_read"] == 1 && r["read"][0]["sheet"] == "a/sheet-02.png",
        "{v}"
    );
    assert_eq!(r["score"]["font"]["answered"], sheets["characters"], "{r}");
}

#[test]
fn the_reader_can_be_saved_in_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let ds = latin_font(&dir.path().join("font"), "Demo");
    let out = dir.path().join("sheets");
    ok(
        Some(&ds),
        &["font", "reading", "sheets", "abc", "--out", str_of(&out)],
    );
    let oracle = dir.path().join("oracle");
    write_oracle(&oracle, &read_key(&out), "font", &[]);
    // Its own settings, so that no other test sees the reader saved.
    let config = dir.path().join("config");
    let with_config = |args: &[&str]| -> Value {
        let mut cmd = loveletter();
        cmd.env("LOVELETTER_CONFIG_DIR", &config)
            .env("ORACLE", &oracle);
        serde_json::from_slice(&cmd.args(args).output().unwrap().stdout).unwrap()
    };
    // Without a reader named or saved, the command says how to name one.
    let v = with_config(&["font", "reading", "read", str_of(&out)]);
    assert_eq!(v["error"]["code"], "validation", "{v}");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("settings set reader"),
        "{v}"
    );
    let reader = oracle_reader(dir.path(), Quirk::None);
    let v = with_config(&["settings", "set", "reader", &reader]);
    assert_eq!(v["result"]["reader"], reader.as_str(), "{v}");
    assert_eq!(
        with_config(&["settings", "show"])["result"]["reader"],
        reader.as_str()
    );
    let v = with_config(&["font", "reading", "read", str_of(&out)]);
    assert!(
        v["result"]["reader_from"] == "settings"
            && v["result"]["read"][0]["sheet"] == "a/sheet-01.png",
        "{v}"
    );
    let v = with_config(&["settings", "set", "reader", "none"]);
    assert!(v["result"]["reader"].is_null(), "{v}");
}

#[test]
fn several_reads_confirm_a_fault_and_tell_the_readers_noise() {
    let dir = tempfile::tempdir().unwrap();
    let ds = latin_font(&dir.path().join("font"), "Demo");
    let copy = latin_font(&dir.path().join("copy"), "Demo");
    let oracle = dir.path().join("oracle");
    let reader = oracle_reader(dir.path(), Quirk::None);
    // The first read: the reader takes a for o and b for x in the font.
    let first = dir.path().join("first");
    ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            "abcdefghij",
            "--against",
            str_of(&copy),
            "--out",
            str_of(&first),
        ],
    );
    let key = read_key(&first);
    write_oracle(&oracle, &key, "font", &[('a', 'o'), ('b', 'x')]);
    write_oracle(&oracle, &key, "reference", &[]);
    let v = read_sheets(&oracle, &[str_of(&first), "--reader", &reader]);
    assert_eq!(
        v["result"]["score"]["comparison"]["faults"]
            .as_array()
            .unwrap()
            .len(),
        2,
        "{v}"
    );
    // The second read sets the two faults again: the reader takes a for o
    // again and reads b right.
    let second = dir.path().join("second");
    ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            "ab",
            "--against",
            str_of(&copy),
            "--seed",
            "2",
            "--out",
            str_of(&second),
        ],
    );
    let key = read_key(&second);
    std::fs::remove_dir_all(&oracle).unwrap();
    write_oracle(&oracle, &key, "font", &[('a', 'o')]);
    write_oracle(&oracle, &key, "reference", &[]);
    read_sheets(&oracle, &[str_of(&second), "--reader", &reader]);

    // Scored together, a is confirmed and b is the reader's noise.
    let score = ok(
        None,
        &["font", "reading", "score", str_of(&first), str_of(&second)],
    );
    let reads = &score["reads"];
    assert!(score["comparison"].is_null(), "{score}");
    assert_eq!(reads["font"].as_array().unwrap().len(), 2, "{score}");
    assert_eq!(reads["reference"].as_array().unwrap().len(), 2, "{score}");
    let confirmed = reads["confirmed"].as_array().unwrap();
    assert!(
        confirmed.len() == 1
            && confirmed[0]["char"] == "a"
            && confirmed[0]["read_as"] == serde_json::json!(["o", "o"])
            && confirmed[0]["same_each_time"] == true,
        "{score}"
    );
    let noise = reads["noise"].as_array().unwrap();
    assert!(
        noise.len() == 1 && noise[0]["char"] == "b" && noise[0]["right_in"] == 1,
        "{score}"
    );
    let agreement = &reads["font_agreement"];
    assert!(
        agreement["read_again"] == 2
            && agreement["flipped"] == 1
            && agreement["misreadings_that_flipped"] == 0.5,
        "{score}"
    );
    let next = score["next_step"].as_str().unwrap();
    assert!(
        next.contains("1 fault is confirmed")
            && next.contains("`glyph show a`: every read took it for o")
            && next.contains("disagree on 1 of the 2 characters"),
        "{next}"
    );

    // Answer files named still score one read per set, and two folders
    // that both hold the font's set are refused, with how to score them
    // together.
    let v = run(
        None,
        &[
            "font",
            "reading",
            "score",
            str_of(&first),
            str_of(&second),
            "--font-answers",
            str_of(&first.join("answers/a/sheet-01.txt")),
        ],
    );
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("name the folders without answer files"),
        "{v}"
    );
    // A folder with no answers saved says how to read it.
    let empty = dir.path().join("unread");
    ok(
        Some(&ds),
        &["font", "reading", "sheets", "ab", "--out", str_of(&empty)],
    );
    let v = run(None, &["font", "reading", "score", str_of(&empty)]);
    assert!(
        v["error"]["code"] == "not_found"
            && v["error"]["hint"]
                .as_str()
                .unwrap()
                .contains("font reading read"),
        "{v}"
    );
}

#[test]
fn a_change_is_read_by_naming_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = latin_font(dir.path(), "Demo");
    let ring = r#"[{"id":"bowl","role":"bowl","skeleton":"arc(250,250,120,120,0,360)"}]"#;
    ok(
        Some(&ds),
        &["glyph", "set-skeleton", "o", "--strokes", ring],
    );
    ok(
        Some(&ds),
        &["glyph", "set-skeleton", "e", "--strokes", ring],
    );
    let history = ok(Some(&ds), &["history"]);
    let id_of = |summary: &str| -> u64 {
        history["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["summary"] == summary)
            .unwrap()["id"]
            .as_u64()
            .unwrap()
    };
    let (o_change, e_change) = (id_of("edit strokes of o"), id_of("edit strokes of e"));
    let o_id = o_change.to_string();

    // --change reads the characters that the change wrote and those built
    // on them, the font right after the change beside the font before it.
    let out = dir.path().join("o");
    let sheets = ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            "--change",
            &o_id,
            "--sample",
            "2",
            "--out",
            str_of(&out),
        ],
    );
    let change = &sheets["change"];
    assert!(
        change["changes"] == serde_json::json!([{"id": o_change, "summary": "edit strokes of o"}])
            && change["changes_read"] == 1,
        "{sheets}"
    );
    let glyphs: Vec<&str> = change["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g.as_str().unwrap())
        .collect();
    assert!(glyphs.contains(&"o") && !glyphs.contains(&"e"), "{sheets}");
    let written = change["characters_written"].as_str().unwrap();
    assert!(
        written.starts_with('o') && !written.contains('e'),
        "{sheets}"
    );
    // ø is built on o, and the change did not write it: it is a user, read
    // as one of at most two.
    let users = change["users_read"].as_str().unwrap();
    assert!(
        change["users"].as_u64().unwrap() >= users.chars().count() as u64
            && users.chars().count() <= 2,
        "{sheets}"
    );
    assert!(
        change["order"].as_str().unwrap().contains("通用规范汉字表"),
        "{sheets}"
    );
    assert_eq!(
        sheets["characters"].as_u64().unwrap() as usize,
        written.chars().count() + users.chars().count(),
        "{sheets}"
    );
    // The reference is the font before the change; the font's set is the
    // font right after it, one change ago.
    let key = read_key(&out);
    assert_eq!(
        key["change"],
        serde_json::json!({"id": o_change, "since": false})
    );
    assert_eq!(
        set_of(&key, "reference")["fonts"][0]["changes_back"],
        2,
        "{key}"
    );
    assert_eq!(set_of(&key, "font")["fonts"][0]["changes_back"], 1, "{key}");

    // --since reads that change and every later one, in the font as it
    // stands.
    let since = ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            "--since",
            &o_id,
            "--out",
            str_of(&dir.path().join("since")),
        ],
    );
    let written = since["change"]["characters_written"].as_str().unwrap();
    assert!(written.contains('o') && written.contains('e'), "{since}");
    assert_eq!(since["change"]["changes_read"], 2, "{since}");
    assert!(
        set_of(&since, "font")["fonts"][0]
            .get("changes_back")
            .is_none(),
        "{since}"
    );

    // Characters named with --change replace the ones that it picks: a
    // second read of a first read's faults, before and after the change.
    let again = ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            "o",
            "--change",
            &o_id,
            "--seed",
            "2",
            "--out",
            str_of(&dir.path().join("again")),
        ],
    );
    assert_eq!(again["characters"], 1, "{again}");

    // A change that the history does not have, or that is undone, is
    // refused with what to do.
    let v = run(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            "--change",
            "999",
            "--out",
            str_of(&out),
        ],
    );
    assert!(
        v["error"]["code"] == "not_found"
            && v["error"]["hint"].as_str().unwrap().contains("history"),
        "{v}"
    );
    ok(Some(&ds), &["undo", "--id", &e_change.to_string()]);
    let v = run(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            "--change",
            &e_change.to_string(),
            "--out",
            str_of(&out),
        ],
    );
    assert!(
        v["error"]["code"] == "validation" && v["error"]["hint"].as_str().unwrap().contains("redo"),
        "{v}"
    );
    // --change and --before both name the reference.
    let v = run(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            "--change",
            &o_id,
            "--before",
            "1",
            "--out",
            str_of(&out),
        ],
    );
    assert_eq!(v["error"]["code"], "usage", "{v}");
}
