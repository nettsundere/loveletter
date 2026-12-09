//! CLI blackbox tests for `font legibility`. The command sets test words and
//! every letter of the font in pictures, and has the platform's text
//! recogniser read them back. It then names the letters that a reader takes
//! for others.
//!
//! A stand-in reader (`LOVELETTER_OCR` naming a script) tests the measure's
//! own logic: which pictures are made, in what language each is read, how a
//! reading is scored, and the reference font beside it. So these tests do not
//! need the real recogniser to work. One real reading per script runs through
//! Apple Vision on macOS, one at a time. It is skipped with a message where
//! Vision cannot read at the moment. On Linux, the test checks the reply for
//! the reading, or for a plain error that says how to get Tesseract and its
//! languages. The reader is `loveletter-ocr`, which `cargo test --workspace`
//! builds beside the CLI.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn reply(font: &Path, args: &[&str], ocr: Option<&str>) -> Value {
    let mut cmd = loveletter();
    if let Some(ocr) = ocr {
        cmd.env("LOVELETTER_OCR", ocr);
    }
    let out = cmd.arg("--font").arg(font).args(args).output().unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

/// `reply`, with every line that the CLI printed on stderr and when it came.
#[cfg(target_os = "macos")]
fn reply_with_progress(font: &Path, args: &[&str]) -> (Value, Vec<(std::time::Instant, String)>) {
    use std::io::{BufRead, BufReader};
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut child = std::process::Command::new(assert_cmd::cargo::cargo_bin("loveletter"))
        .env("LOVELETTER_CONFIG_DIR", config.path())
        .arg("--font")
        .arg(font)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let err = child.stderr.take().unwrap();
    let lines = std::thread::spawn(move || {
        BufReader::new(err)
            .lines()
            .map_while(Result::ok)
            .map(|line| (std::time::Instant::now(), line))
            .collect::<Vec<_>>()
    });
    let out = child.wait_with_output().unwrap();
    let v = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (v, lines.join().unwrap())
}

/// The longest time that the text recogniser went without a sign of
/// progress, as the CLI reports it on stderr (`text recogniser: 12 of 400 —
/// reading`). Three waits do not count:
/// - the time between two readings, when the CLI draws the pictures;
/// - a wait for the machine's turn, which belongs to another reading;
/// - a wait after a step of the preparation of the model. The reader bounds
///   that wait itself, with five times its allowance, since ending it there
///   makes the next reading start the preparation over.
#[cfg(target_os = "macos")]
fn longest_silence(lines: &[(std::time::Instant, String)]) -> std::time::Duration {
    let progress: Vec<&(std::time::Instant, String)> = lines
        .iter()
        .filter(|(_, l)| l.starts_with("text recogniser: "))
        .collect();
    progress
        .windows(2)
        .filter(|pair| {
            let said = &pair[0].1;
            !said.ends_with("\u{2014} done")
                && !said.contains("waiting for another reading")
                && !said.contains("preparing its text model")
        })
        .map(|pair| pair[1].0 - pair[0].0)
        .max()
        .unwrap_or_default()
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = reply(font, args, None);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// `ok`, read by the reader at `ocr`.
#[cfg(unix)]
fn ok_read_by(font: &Path, args: &[&str], ocr: &Path) -> Value {
    let v = reply(font, args, Some(ocr.to_str().unwrap()));
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A stand-in for `loveletter-ocr` that reads every picture as one word of
/// the language that it is asked for (中国 in Chinese, мышь in Russian,
/// minimum otherwise). The pictures of the system fonts that check a
/// misreading (`f2-…` and on) it reads right, by their names, so what it
/// misreads stays the font's fault. It takes the reader's own arguments, and gives the
/// reader's reply and exit status. So a test can check what the measure sends,
/// and how it scores the answer, without a recogniser. The test then does not
/// depend on a recogniser that may be busy, locked or missing.
#[cfg(unix)]
fn stand_in_reader(dir: &Path) -> PathBuf {
    stand_in_reader_logging(dir, None)
}

/// [`stand_in_reader`], which also records every call in `calls` when a log is
/// named. Each call is a line with the number of pictures that it was given;
/// `--warm` is a call with none.
#[cfg(unix)]
fn stand_in_reader_logging(dir: &Path, calls: Option<&Path>) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("stand-in-reader.sh");
    let log = calls.map_or_else(String::new, |c| format!("echo \"$n\" >> '{}'", c.display()));
    std::fs::write(
        &script,
        format!(
            r#"#!/bin/sh
if [ "$1" = "--can-read" ]; then
  printf '{{"can_read":[%s]}}\n' "$(echo "$2" | tr ',' '\n' | sed 's/.*/"&"/' | paste -sd, -)"
  exit 0
fi
languages=""
pictures=""
n=0
while [ $# -gt 0 ]; do
  case "$1" in
    --languages) languages="$2"; shift 2 ;;
    --timeout) shift 2 ;;
    --warm) shift ;;
    *) pictures="$pictures
$1"; n=$((n+1)); shift ;;
  esac
done
{log}
case "$languages" in
  zh*) word="中国" ;;
  ru*) word="мышь" ;;
  *) word="minimum" ;;
esac
IFS='
'
for picture in $pictures; do
  [ -r "$picture" ] || {{ echo "the file could not be read" >&2; exit 1; }}
  text="$word"
  case "$(basename "$picture")" in
    f[2-9]-*) text=$(basename "$picture" .png | sed -E 's/^f[0-9]+-(w[0-9]+|[cx][0-9]+-p[0-9]+)-//') ;;
  esac
  printf '{{"width":100,"height":20,"lines":[{{"text":"%s","box":[0,0,100,20]}}]}}
' "$text"
done
"#
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// A stand-in reader that reads every picture as its name (`f0-w23-mint`), except
/// the picture named `mute`. That one comes back with no text at all, as when
/// a reader under load gives up on a picture.
#[cfg(unix)]
fn reader_mute_on(dir: &Path, mute: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("reader-mute.sh");
    std::fs::write(
        &script,
        format!(
            r#"#!/bin/sh
pictures=""
while [ $# -gt 0 ]; do
  case "$1" in
    --languages) shift 2 ;;
    --timeout) shift 2 ;;
    --warm) shift ;;
    *) pictures="$pictures
$1"; shift ;;
  esac
done
IFS='
'
for picture in $pictures; do
  text=$(basename "$picture" .png)
  if [ "$text" = "{mute}" ]; then
    printf '{{"width":100,"height":20,"lines":[]}}
'
  else
    printf '{{"width":100,"height":20,"lines":[{{"text":"%s","box":[0,0,100,20]}}]}}
' "$text"
  fi
done
"#
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// A word that the reader found no text in is not a misreading. It is listed
/// as `unread` and left out of both scores. The next step says to read it
/// again on a quiet machine before redrawing anything. Why here: a stand-in
/// produces the reader's silence, because no real reader can be made to give
/// up on one word.
#[cfg(unix)]
#[test]
fn a_word_the_reader_found_no_text_in_is_unread_not_misread() {
    let (dir, ds) = printed_font();
    // The pictures are named by number and text (`f0-w23-mint`). A first reading that
    // returns each name shows which picture holds the word `mute`.
    let naming = reader_mute_on(dir.path(), "none");
    let named = ok_read_by(
        &ds,
        &["font", "legibility", "--words", "mute", "mint"],
        &naming,
    );
    let picture_of_mute = named["misread"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["word"] == "mute")
        .map(|m| m["read"].as_str().unwrap().to_owned())
        .expect("mute is read as its picture's name");
    let reader = reader_mute_on(dir.path(), &picture_of_mute);
    let l = ok_read_by(
        &ds,
        &["font", "legibility", "--words", "mute", "mint"],
        &reader,
    );
    assert_eq!(l["unread"], serde_json::json!(["mute"]), "{l}");
    assert!(
        l["misread"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["word"] != "mute"),
        "{l}"
    );
    // Every other word was read as its picture's name, so each one is misread.
    let tested = l["words_tested"].as_u64().unwrap();
    assert_eq!(l["words_read"], 0, "{l}");
    assert_eq!(
        l["misread"].as_array().unwrap().len() as u64,
        tested - 1,
        "{l}"
    );
    assert_eq!(named["words_tested"], tested, "{l}");
    // The score counts only the words that the reader read. It is the same as
    // before, when `mute` was misread like the rest. The silence does not
    // lower it.
    assert_eq!(l["score"], named["score"], "{l}");
    assert!(
        l["next_step"]
            .as_str()
            .unwrap()
            .contains("found no text in 1 word (mute), left out of the score"),
        "{l}"
    );

    // Nothing is remembered of a word that the reader found no text in. When a
    // reader that reads it reads it again with the memory on, the word is read.
    // (If the memory kept the reader's silence, that result would stand for
    // every later run, on a quiet machine too.)
    let memory = dir.path().join("readings");
    let out = loveletter()
        .env("LOVELETTER_OCR", &reader)
        .env("LOVELETTER_READINGS_DIR", &memory)
        .arg("--font")
        .arg(&ds)
        .args(["font", "legibility", "--words", "mute", "mint"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
    assert_eq!(v["result"]["unread"], serde_json::json!(["mute"]), "{v}");
    let hears = reader_mute_on(dir.path(), "none");
    let out = loveletter()
        .env("LOVELETTER_OCR", &hears)
        .env("LOVELETTER_READINGS_DIR", &memory)
        .arg("--font")
        .arg(&ds)
        .args(["font", "legibility", "--words", "mute", "mint"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
    assert!(v["result"]["unread"].is_null(), "{v}");
}

/// A picture read once on this machine is remembered, with its language and
/// its reader, and is not read again:
/// - a second `font legibility` of an unchanged font asks the reader for
///   nothing (the reader is not even started, so it waits for no reading turn);
/// - after a change, only the pictures that the change touched are read;
/// - an empty `LOVELETTER_READINGS_DIR` turns the memory off.
#[cfg(unix)]
#[test]
fn a_picture_read_before_is_remembered_and_the_reader_is_not_asked_again() {
    let (dir, ds) = printed_font();
    let calls = dir.path().join("calls");
    let reader = stand_in_reader_logging(dir.path(), Some(&calls));
    let memory = dir.path().join("readings");
    let run = |memory: &Path| -> Value {
        let out = loveletter()
            .env("LOVELETTER_OCR", &reader)
            .env("LOVELETTER_READINGS_DIR", memory)
            .arg("--font")
            .arg(&ds)
            .args(["font", "legibility", "--words", "mummy"])
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
        assert_eq!(v["ok"], true, "{v}");
        v["result"].clone()
    };
    // How many pictures the reader was given, over every call so far.
    let pictures_read = || -> u64 {
        std::fs::read_to_string(&calls)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.trim().parse::<u64>().ok())
            .sum()
    };
    let first = run(&memory);
    let read_first = pictures_read();
    assert!(read_first > 0, "{first}");
    let log_after_first = std::fs::read(&calls).unwrap();

    let second = run(&memory);
    assert_eq!(
        std::fs::read(&calls).unwrap(),
        log_after_first,
        "the reader was called again for pictures it had read"
    );
    assert_eq!(second["score"], first["score"], "{second}");
    assert_eq!(second["characters"], first["characters"], "{second}");

    // With the memory off, every picture is read again.
    run(Path::new(""));
    assert_eq!(pictures_read(), read_first * 2);

    // A wider `m` changes the pictures that set an m, and those alone.
    ok(&ds, &["glyph", "set-advance", "m", "--advance", "1280"]);
    run(&memory);
    let read_after_change = pictures_read() - read_first * 2;
    assert!(
        read_after_change > 0 && read_after_change < read_first,
        "{read_after_change} of {read_first} pictures read again"
    );
}

/// The tests that read through the real recogniser take turns in this
/// process too. The reader already takes the machine's single reading turn
/// itself, so this lock is not for the reader's safety. It makes sure that a
/// test with a time limit on its reading measures its own reading, not
/// another test's.
#[cfg(target_os = "macos")]
pub(crate) static VISION: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A printed Latin font, every placeholder accepted.
pub(crate) fn printed_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "latin-basic",
        ],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The letters at fault, as `(letter, glyph)`.
#[cfg(target_os = "macos")]
fn at_fault(l: &Value) -> Vec<(String, String)> {
    l["letters_at_fault"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["letter"].as_str().unwrap().to_owned(),
                f["glyph"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// A plainly drawn printed font reads back correctly. An `m` drawn as two `n`s
/// with a gap between them is read as something else. The misreadings and the
/// next step then name the letter `m` and its glyph.
#[cfg(target_os = "macos")]
#[test]
fn a_printed_font_reads_and_a_broken_m_is_named() {
    let _turn = VISION.lock().unwrap_or_else(|e| e.into_inner());
    let (_dir, ds) = printed_font();
    let v = reply(&ds, &["font", "legibility", "--words", "mummy"], None);
    if reader_away(&v) {
        return;
    }
    assert_eq!(v["ok"], true, "{v}");
    let l = v["result"].clone();
    assert!(l["score"].as_f64().unwrap() >= 0.9, "{l}");
    assert!(l["words_tested"].as_u64().unwrap() >= 10, "{l}");
    let tested_mummy = l["misread"]
        .as_array()
        .unwrap()
        .iter()
        .all(|m| m["word"] != "mummy");
    assert!(tested_mummy, "{l}");
    // A Latin font is not tried on Cyrillic words that it cannot set at all.
    assert!(
        l["not_set"]
            .as_array()
            .unwrap()
            .iter()
            .all(|u| u["word"] != "шиншилла"),
        "{l}"
    );

    ok(
        &ds,
        &[
            "glyph",
            "set-components",
            "m",
            "--components",
            r#"[{"base":"n","transform":[1,0,0,1,0,0]},{"base":"n","transform":[1,0,0,1,700,0]}]"#,
        ],
    );
    ok(&ds, &["glyph", "set-advance", "m", "--advance", "1280"]);
    let broken = ok(&ds, &["font", "legibility"]);
    assert!(
        broken["score"].as_f64().unwrap() < l["score"].as_f64().unwrap(),
        "{broken}"
    );
    let faults = at_fault(&broken);
    assert_eq!(faults.first(), Some(&("m".into(), "m".into())), "{broken}");
    // Which of the words with an m Vision misreads changes with its model:
    // minimum on 2026-10-01, and rumination and aluminium on 2026-10-14, when
    // it guessed minimum correctly from the word. One of them is misread, and
    // its fault names the m.
    let with_m = broken["misread"].as_array().unwrap().iter().find(|m| {
        m["faults"][0]["said"]
            .as_str()
            .is_some_and(|said| said.starts_with("m read as"))
    });
    assert!(with_m.is_some(), "a word misread at its m: {broken}");
    assert!(
        broken["next_step"].as_str().unwrap().contains("`m`"),
        "{broken}"
    );
}

/// `font join check` reports the legibility of the joined words beside the
/// geometry of each join. The stand-in reader reads every word as `minimum`,
/// so only that word reads as written.
#[cfg(unix)]
#[test]
fn join_check_says_how_the_joined_words_read() {
    let (dir, ds) = printed_font();
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let reader = stand_in_reader(dir.path());
    let check = ok_read_by(&ds, &["font", "join", "check", "--top", "3"], &reader);
    let legibility = &check["legibility"];
    assert_eq!(legibility["words_read"], 1, "{check}");
    assert!(
        legibility["score"]
            .as_f64()
            .is_some_and(|s| (0.0..1.0).contains(&s)),
        "{check}"
    );
    assert!(legibility["letters_at_fault"].is_array(), "{check}");
    assert!(
        legibility["misread"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["word"] == "modern" && m["read"] == "minimum"),
        "{check}"
    );
}

/// Where no recogniser can run, `font legibility` says so in plain words, and
/// says how to get one. `font join check` still answers, and says that
/// legibility could not be read.
#[test]
fn without_a_recogniser_the_reply_says_how_to_get_one() {
    let (dir, ds) = printed_font();
    let nowhere = dir.path().join("no-such-reader");
    let nowhere = nowhere.to_str().unwrap();
    let v = reply(&ds, &["font", "legibility"], Some(nowhere));
    assert_eq!(v["ok"], false, "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("text recogniser"),
        "{v}"
    );
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("Tesseract"),
        "{v}"
    );

    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let check = reply(&ds, &["font", "join", "check", "--top", "1"], Some(nowhere));
    assert_eq!(check["ok"], true, "{check}");
    assert!(
        check["result"]["legibility"]["unavailable"]
            .as_str()
            .unwrap()
            .contains("text recogniser"),
        "{check}"
    );
}

/// On Linux the reader uses Tesseract. Where Tesseract is installed, the words
/// are read. Where it is not, the error says how to install it.
#[cfg(target_os = "linux")]
#[test]
fn on_linux_legibility_reads_or_says_how_to_get_tesseract() {
    let (_dir, ds) = printed_font();
    let v = reply(&ds, &["font", "legibility"], None);
    if v["ok"] == true {
        assert!(v["result"]["score"].as_f64().is_some(), "{v}");
    } else {
        let said = format!("{} {}", v["error"]["message"], v["error"]["hint"]);
        assert!(
            said.contains("Tesseract") || said.contains("tesseract"),
            "{v}"
        );
    }
}

/// On Windows the reader uses Windows.Media.Ocr. A plainly drawn printed font
/// reads back, set large enough that the test measures the reader and not
/// its smallest sizes. Where Windows has no recogniser for English, the reply
/// says that the recogniser cannot read the language and how to add one.
#[cfg(windows)]
#[test]
fn on_windows_a_printed_font_reads_or_says_how_to_add_a_recogniser() {
    let (_dir, ds) = printed_font();
    let v = reply(
        &ds,
        &["font", "legibility", "--words", "mummy", "--size", "48"],
        None,
    );
    if v["ok"] != true {
        let said = format!("{} {}", v["error"]["message"], v["error"]["hint"]);
        assert!(
            said.contains("Add-WindowsCapability") || said.contains("in Settings"),
            "{v}"
        );
        eprintln!("skipped: no recogniser for English on this Windows: {said}");
        return;
    }
    let l = &v["result"];
    if l["not_readable"].as_array().is_some_and(|n| !n.is_empty()) {
        eprintln!("skipped: no recogniser for English on this Windows: {l}");
        return;
    }
    assert!(l["words_tested"].as_u64().unwrap() >= 10, "{l}");
    assert!(l["score"].as_f64().unwrap() >= 0.8, "{l}");
}

/// `--no-legibility` leaves the recogniser out of `font join check`. The reply
/// holds the geometry alone, with no `legibility`, even where no reader could
/// run.
#[test]
fn join_check_without_legibility_is_the_geometry_alone() {
    let (dir, ds) = printed_font();
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let nowhere = dir.path().join("no-such-reader");
    let check = reply(
        &ds,
        &["font", "join", "check", "--top", "1", "--no-legibility"],
        Some(nowhere.to_str().unwrap()),
    );
    assert_eq!(check["ok"], true, "{check}");
    assert!(check["result"]["pairs"].is_array(), "{check}");
    assert!(check["result"].get("legibility").is_none(), "{check}");
}

/// A small Han font: the cjk-basic template, every character as seeded.
#[cfg(unix)]
fn han_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Han",
            "--style",
            "Regular",
            "--template",
            "cjk-basic",
        ],
        &[],
    )
}

/// Whether a reply is the reader reporting that it cannot read here and now
/// (the Mac's screen locked, its model compiler stuck, Vision failing under
/// load; a Windows without a recogniser for the language). The test then
/// has nothing to measure, and says so.
#[cfg(any(target_os = "macos", windows))]
pub(crate) fn reader_away(v: &Value) -> bool {
    // A reader that gave up names its reason, whatever its words.
    let stated = v["error"]["details"]["recogniser"].is_string();
    let away = v["ok"] == false
        && (stated
            || v["error"]["message"].as_str().is_some_and(|m| {
                if cfg!(windows) {
                    m.contains("has no text recogniser for")
                } else {
                    m.contains("did not answer")
                        || m.contains("screen is locked")
                        || m.contains("could not run on this Mac")
                        || m.contains("could not read the test words")
                }
            }));
    if away {
        eprintln!(
            "skipped: the platform's text recogniser cannot read now: {}",
            v["error"]["message"]
        );
    }
    away
}

/// The kana template reads as Japanese. The hiragana and katakana that a
/// reader once took for others (の as 0, ぬ as 1, れ as ロ, セ as ヒ, タ as ク,
/// ほ as は) are set in common words and read back. The words are real ones,
/// since the reader relies on its language model, as a person does. A few
/// words that it still misreads (セミ as せミ) are allowed, but not most.
#[cfg(target_os = "macos")]
#[test]
fn a_kana_font_is_read_as_japanese() {
    let _turn = VISION.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Kana", "--style", "Regular"])
        .args(["--template", "kana-basic"])
        .assert()
        .success();
    let ds = dir.path().join("Kana.designspace");
    let words = [
        "いぬ",
        "たぬき",
        "ぬの",
        "ねこ",
        "おかね",
        "わたし",
        "かわ",
        "これ",
        "あれ",
        "きのこ",
        "もの",
        "のり",
        "ほし",
        "ほん",
        "セーター",
        "タクシー",
        "アメリカ",
        "タコ",
    ];
    let mut args = vec!["font", "legibility", "--words"];
    args.extend(words);
    let v = reply(&ds, &args, None);
    if reader_away(&v) {
        return;
    }
    assert_eq!(v["ok"], true, "{v}");
    let l = &v["result"];
    let misread: Vec<&str> = l["misread"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["word"].as_str().unwrap())
        .filter(|w| words.contains(w))
        .collect();
    assert!(
        misread.len() <= 2,
        "{misread:?} of {} words misread: {l}",
        words.len()
    );
}

/// Han is read as Chinese:
/// - the template's ideographs, alone and in words, score above zero;
/// - the reader is told zh-Hans;
/// - the characters read alone are counted one by one, with what each
///   misread one was read as;
/// - the template's confusables (土 士, 人 八, 千 干) are set side by side.
///
/// The same reading against the font's own build (`--against`) comes beside
/// it.
#[cfg(target_os = "macos")]
#[test]
fn a_han_font_is_read_as_chinese() {
    let _turn = VISION.lock().unwrap_or_else(|e| e.into_inner());
    let (dir, ds) = han_font();
    let ttf = dir.path().join("Han.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let (v, progress) = reply_with_progress(
        &ds,
        &[
            "font",
            "legibility",
            "--words",
            "明天",
            "好人",
            "中国",
            "时间",
            "--against",
            ttf.to_str().unwrap(),
        ],
    );
    if reader_away(&v) {
        return;
    }
    assert_eq!(v["ok"], true, "{v}");
    let l = &v["result"];
    // A limit that catches a reader that hangs (when its model compile is
    // killed under it). It is not a time budget, so it is measured from the
    // reader's last sign of progress, not from the start: at a load of 300
    // to 450, healthy readings took 668 s and 686 s in all.
    let longest = longest_silence(&progress);
    assert!(
        longest < std::time::Duration::from_secs(300),
        "{longest:?} without progress: {:?}",
        progress.iter().map(|(_, l)| l).collect::<Vec<_>>()
    );
    assert_eq!(l["size"], 24, "{l}");
    assert!(
        l["languages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == "zh-Hans"),
        "{l}"
    );
    // The template's 300 ideographs are crude, but most read.
    let characters = &l["characters"];
    assert!(
        characters["characters_tested"].as_u64().unwrap() >= 200,
        "{characters}"
    );
    let alone = characters["score"].as_f64().unwrap();
    assert!((0.3..=1.0).contains(&alone), "{characters}");
    assert!(l["letter_score"].as_f64().unwrap() > 0.3, "{l}");
    // Each misread character names its glyph and how often it was read
    // wrongly. What it was taken for is mostly another ideograph (a Chinese
    // reader may still see a T in 丁), never a word of Latin letters.
    let misread = characters["misread"].as_array().unwrap();
    let mut han = 0usize;
    let mut other = 0usize;
    for m in misread {
        assert!(m["glyph"].as_str().unwrap().starts_with("uni"), "{m}");
        assert!(m["said"].as_str().unwrap().contains(" of "), "{m}");
        for r in m["read_as"].as_array().unwrap() {
            let text = r["text"].as_str().unwrap();
            assert!(text.chars().count() <= 2, "{m}");
            if text.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)) {
                han += 1;
            } else if !text.is_empty() {
                other += 1;
            }
        }
    }
    assert!(
        han >= other,
        "{han} ideographs against {other} others: {misread:?}"
    );
    let sets: Vec<&str> = l["confusables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["characters"].as_str().unwrap())
        .collect();
    assert!(sets.contains(&"土士"), "{sets:?}");
    // The built font reads the same way, and the reference is the built file.
    let against = &l["against"];
    assert_eq!(against["font"], "Han.ttf", "{against}");
    assert_eq!(
        against["characters"]["characters_tested"], characters["characters_tested"],
        "{against}"
    );
    assert!(l["next_step"].as_str().unwrap().contains("Han.ttf"), "{l}");
}

/// The measure's own logic, checked with the stand-in reader. In a font of
/// Han and Latin:
/// - its Han pictures are read in Chinese and its Latin ones in English, so
///   中国 and minimum read as written and every other word as one of them;
/// - every letter that it draws is read alone once per pixel phase;
/// - the confusable sets that it draws are set side by side;
/// - the reference font given with --against is read the same way;
/// - --languages overrides the script's own languages.
#[cfg(unix)]
#[test]
fn every_script_is_read_in_its_own_language_beside_a_reference() {
    let (dir, ds) = han_font();
    ok(&ds, &["font", "add-template", "latin-basic"]);
    ok(&ds, &["glyph", "derive", "--all"]);
    let ttf = dir.path().join("Han.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let reader = stand_in_reader(dir.path());
    let l = ok_read_by(
        &ds,
        &[
            "font",
            "legibility",
            "--words",
            "明天",
            "modern",
            "--size",
            "16",
            "--against",
            ttf.to_str().unwrap(),
        ],
        &reader,
    );
    assert_eq!(l["size"], 16, "{l}");
    let languages = l["languages"].as_array().unwrap();
    assert!(languages.contains(&"zh-Hans".into()), "{l}");
    assert!(languages.contains(&"en-US".into()), "{l}");
    let read_as = |l: &Value, word: &str| -> Option<String> {
        l["misread"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["word"] == word)
            .map(|m| m["read"].as_str().unwrap().to_owned())
    };
    assert_eq!(read_as(&l, "明天").as_deref(), Some("中国"), "{l}");
    assert_eq!(read_as(&l, "modern").as_deref(), Some("minimum"), "{l}");
    assert_eq!(read_as(&l, "中国"), None, "{l}");
    assert_eq!(read_as(&l, "minimum"), None, "{l}");
    assert!(l["words_read"].as_u64().unwrap() >= 2, "{l}");

    // Every drawn letter alone, three phases at 16 px.
    let characters = &l["characters"];
    let tested = characters["characters_tested"].as_u64().unwrap();
    assert!(tested >= 300, "{characters}");
    assert_eq!(characters["readings"], tested * 3, "{characters}");
    let tu = characters["misread"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["character"] == "土")
        .expect("土 is read alone");
    assert_eq!(tu["glyph"], "uni571F", "{tu}");
    assert_eq!(
        (tu["right"].as_u64(), tu["of"].as_u64()),
        (Some(0), Some(3)),
        "{tu}"
    );
    assert!(!tu["read_as"].as_array().unwrap().is_empty(), "{tu}");
    assert!(tu["said"].as_str().unwrap().contains("of 3 times"), "{tu}");
    let sets: Vec<(&str, Vec<&str>)> = l["confusables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["characters"].as_str().unwrap(),
                s["members"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|m| m["character"].as_str().unwrap())
                    .collect(),
            )
        })
        .collect();
    let members = |set: &str| -> Vec<&str> {
        sets.iter()
            .find(|(s, _)| *s == set)
            .map(|(_, m)| m.clone())
            .unwrap_or_default()
    };
    assert_eq!(members("土士"), vec!["土", "士"], "{sets:?}");
    assert!(members("人入八").contains(&"人"), "{sets:?}");
    assert!(members("人入八").contains(&"八"), "{sets:?}");
    assert_eq!(members("il"), vec!["i", "l"], "{sets:?}");

    // The reference, read the same way.
    let against = &l["against"];
    assert_eq!(against["font"], "Han.ttf", "{against}");
    assert_eq!(against["size"], 16, "{against}");
    assert_eq!(
        read_as(against, "明天").as_deref(),
        Some("中国"),
        "{against}"
    );
    assert_eq!(
        against["characters"]["characters_tested"], characters["characters_tested"],
        "{against}"
    );
    assert!(against.get("against").is_none(), "{against}");
    assert!(l["next_step"].as_str().unwrap().contains("Han.ttf"), "{l}");

    // --languages: every picture read in the languages given.
    let l = ok_read_by(
        &ds,
        &[
            "font",
            "legibility",
            "--words",
            "明天",
            "--languages",
            "ru-RU",
        ],
        &reader,
    );
    assert_eq!(l["languages"], serde_json::json!(["ru-RU"]), "{l}");
    assert_eq!(read_as(&l, "明天").as_deref(), Some("мышь"), "{l}");
    assert_eq!(l["size"], 24, "{l}");
    assert_eq!(
        l["characters"]["readings"], l["characters"]["characters_tested"],
        "{l}"
    );
}

/// A stand-in reader with no model for Greek, as Apple Vision has none. It
/// answers `--can-read` with every language but `el-GR`, records each
/// question in `asked`, and reads every picture as `minimum`, except those
/// of the system fonts that check a misreading, which it reads right.
#[cfg(unix)]
fn reader_without_greek(dir: &Path, asked: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("reader-without-greek.sh");
    std::fs::write(
        &script,
        format!(
            r#"#!/bin/sh
if [ "$1" = "--can-read" ]; then
  echo "$2" >> '{asked}'
  known=$(echo "$2" | tr ',' '\n' | grep -v '^el' | sed 's/.*/"&"/' | paste -sd, -)
  printf '{{"can_read":[%s]}}\n' "$known"
  exit 0
fi
while [ $# -gt 0 ]; do
  case "$1" in
    --languages|--timeout) shift 2 ;;
    --warm) shift ;;
    *) text=minimum
       case "$(basename "$1")" in
         f[2-9]-*) text=$(basename "$1" .png | sed -E 's/^f[0-9]+-(w[0-9]+|[cx][0-9]+-p[0-9]+)-//') ;;
       esac
       printf '{{"width":100,"height":20,"lines":[{{"text":"%s","box":[0,0,100,20]}}]}}\n' "$text"; shift ;;
  esac
done
"#,
            asked = asked.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// A script whose language the reader has no model for is left out of the
/// reading, and the reply names it. Apple Vision reads Greek as Cyrillic and
/// does not say so, which would count every Greek letter as a fault of the
/// drawing. A Mac remembers the reader's answer, so an unchanged reader is
/// asked once there: Vision's languages change only with macOS. Linux and
/// Windows ask on every reading, since a language added to the system
/// changes the answer. Why here: the stand-in is the only reader whose
/// languages a test can choose.
#[cfg(unix)]
#[test]
fn a_script_the_reader_cannot_read_is_left_out_and_named() {
    let (dir, ds) = printed_font();
    ok(&ds, &["font", "add-template", "greek-basic"]);
    ok(&ds, &["glyph", "derive", "--all"]);
    let asked = dir.path().join("asked");
    let reader = reader_without_greek(dir.path(), &asked);
    let memory = dir.path().join("readings");
    let run = || -> Value {
        let out = loveletter()
            .env("LOVELETTER_OCR", &reader)
            .env("LOVELETTER_READINGS_DIR", &memory)
            .arg("--font")
            .arg(&ds)
            .args(["font", "legibility", "--words", "καλημέρα"])
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
        assert_eq!(v["ok"], true, "{v}");
        v["result"].clone()
    };
    let l = run();
    assert_eq!(
        l["not_readable"],
        serde_json::json!([{ "script": "greek", "language": "el-GR" }]),
        "{l}"
    );
    assert!(
        !l["languages"].as_array().unwrap().contains(&"el-GR".into()),
        "{l}"
    );
    let misread = l["characters"]["misread"].as_array().unwrap();
    assert!(
        !misread.iter().any(|m| m["character"] == "λ"),
        "a Greek letter was read: {l}"
    );
    assert!(misread.iter().any(|m| m["character"] == "a"), "{l}");
    assert!(l["next_step"].as_str().unwrap().contains("greek"), "{l}");

    let again = run();
    assert_eq!(again["not_readable"], l["not_readable"], "{again}");
    let questions = std::fs::read_to_string(&asked).unwrap();
    let asked_times = if cfg!(target_os = "macos") { 1 } else { 2 };
    assert_eq!(questions.lines().count(), asked_times, "{questions}");
}

/// On Linux the Han reading needs Tesseract's Chinese data: with it, the
/// characters are read; without it, the reply names the package to install.
#[cfg(target_os = "linux")]
#[test]
fn on_linux_han_reads_or_says_how_to_get_chinese() {
    let (_dir, ds) = han_font();
    let v = reply(&ds, &["font", "legibility", "--words", "中国"], None);
    if v["ok"] == true {
        assert!(
            v["result"]["characters"]["score"].as_f64().unwrap() > 0.0,
            "{v}"
        );
    } else {
        let said = format!("{} {}", v["error"]["message"], v["error"]["hint"]);
        assert!(said.contains("tesseract-ocr-chi-sim"), "{v}");
    }
}

/// A reader that never answers is stopped, not waited on. Within seconds,
/// `font legibility` reports that the recogniser did not answer, in plain
/// words with the next step. `font join check` reports legibility as
/// unavailable.
#[cfg(unix)]
#[test]
fn a_reader_that_never_answers_is_reported_not_waited_on() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, ds) = printed_font();
    let sleeper = dir.path().join("sleeping-reader.sh");
    std::fs::write(&sleeper, "#!/bin/sh\nexec sleep 60\n").unwrap();
    std::fs::set_permissions(&sleeper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let run = |args: &[&str]| {
        let started = std::time::Instant::now();
        let out = loveletter()
            .env("LOVELETTER_OCR", &sleeper)
            .env("LOVELETTER_OCR_TIMEOUT", "1")
            .arg("--font")
            .arg(&ds)
            .args(args)
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
        (v, started.elapsed())
    };
    let (v, took) = run(&["font", "legibility"]);
    // Drawing the pictures comes first, and the reader's allowance does not
    // count it. On a busy machine, drawing alone takes seconds. This bound
    // catches a wait of minutes on the reader.
    assert!(took < std::time::Duration::from_secs(40), "{took:?}");
    assert_eq!(v["ok"], false, "{v}");
    // A reader that never answers is on its first reading, which may be
    // preparing the recogniser's model. So it gets five times the allowance,
    // and the hint names the cost of stopping it.
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("did not answer within 5 s, its first reading"),
        "{v}"
    );
    let hint = v["error"]["hint"].as_str().unwrap();
    assert!(hint.contains("LOVELETTER_OCR_TIMEOUT"), "{v}");
    assert!(hint.contains("the preparation over"), "{v}");

    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let (check, took) = run(&["font", "join", "check", "--top", "1"]);
    assert!(took < std::time::Duration::from_secs(40), "{took:?}");
    assert_eq!(check["ok"], true, "{check}");
    assert!(
        check["result"]["legibility"]["unavailable"]
            .as_str()
            .unwrap()
            .contains("did not answer"),
        "{check}"
    );
}

/// A stand-in for `loveletter-ocr` that gives up at once, as the reader's
/// watchdog does: it writes `words` for people and states `reason` on a
/// line of its own, then exits with status 3.
#[cfg(unix)]
fn reader_that_stops(dir: &Path, name: &str, words: &str, reason: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join(name);
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho '{words}' >&2\necho '{{\"state\":\"stopped\",\"reason\":\"{reason}\"}}' >&2\nexit 3\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// What Apple Vision's reader says when its model is not ready.
#[cfg(unix)]
const PREPARING_WORDS: &str = "Apple Vision is preparing its text model for this reader, and it \
                               was not done within 600 s. A reading that is ended before the \
                               preparation is done makes the next one start it over.";

/// A reader that is still preparing its text model when its allowance runs
/// out is reported as not ready. (Apple Vision compiles the model once on
/// this Mac, which takes minutes.) The reply gives what
/// the reader said, and its reason in `details.recogniser`. It also says
/// that a reading stopped before the preparation is done starts the
/// preparation over. `font join check` says the same in `unavailable`.
#[cfg(unix)]
#[test]
fn a_reader_still_preparing_its_model_is_reported_as_not_ready() {
    let (dir, ds) = printed_font();
    let preparing = reader_that_stops(
        dir.path(),
        "preparing-reader.sh",
        PREPARING_WORDS,
        "preparing",
    );
    let reader = preparing.to_str().unwrap();
    let v = reply(&ds, &["font", "legibility"], Some(reader));
    assert_eq!(v["ok"], false, "{v}");
    let message = v["error"]["message"].as_str().unwrap();
    assert!(message.contains("not ready"), "{v}");
    assert!(message.contains("preparing its text model"), "{v}");
    assert_eq!(v["error"]["details"]["recogniser"], "preparing", "{v}");
    let hint = v["error"]["hint"].as_str().unwrap();
    assert!(hint.contains("start it over"), "{v}");
    assert!(hint.contains("600 s"), "{v}");
    // The state line is for the measure, not for people.
    assert!(!hint.contains("\"state\""), "{v}");

    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let check = reply(&ds, &["font", "join", "check", "--top", "1"], Some(reader));
    assert_eq!(check["ok"], true, "{check}");
    assert!(
        check["result"]["legibility"]["unavailable"]
            .as_str()
            .unwrap()
            .contains("preparing its text model"),
        "{check}"
    );
}

/// The measure concludes from the reason that the reader states, never from
/// its words. Other words with a reason give that reason's conclusion, and
/// the words of one reason with the code of another give the other's. A
/// reader that gives up without stating why is one that did not answer.
#[cfg(unix)]
#[test]
fn the_reason_the_reader_states_decides_and_its_words_do_not() {
    let (dir, ds) = printed_font();
    let concludes = |name: &str, words: &str, reason: &str| {
        let reader = reader_that_stops(dir.path(), name, words, reason);
        let v = reply(&ds, &["font", "legibility"], reader.to_str());
        assert_eq!(v["ok"], false, "{v}");
        assert_eq!(v["error"]["details"]["recogniser"], reason, "{v}");
        v["error"]["message"].as_str().unwrap().to_owned()
    };
    let reworded = concludes(
        "reworded.sh",
        "Vision still builds its model; leave it be.",
        "preparing",
    );
    assert!(reworded.contains("not ready"), "{reworded}");
    let locked = concludes("locked.sh", "The Mac cannot read just now.", "locked");
    assert!(locked.contains("screen is locked"), "{locked}");
    let busy = concludes("busy.sh", PREPARING_WORDS, "busy");
    assert!(busy.contains("did not answer"), "{busy}");
    assert!(!busy.contains("not ready"), "{busy}");

    // Status 3 with nothing stated: the reader did not answer, for no
    // reason that it knows.
    let silent = dir.path().join("silent.sh");
    std::fs::write(
        &silent,
        "#!/bin/sh\necho 'the screen is locked, it seems' >&2\nexit 3\n",
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&silent, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let v = reply(&ds, &["font", "legibility"], silent.to_str());
    assert_eq!(v["error"]["details"]["recogniser"], "unknown", "{v}");
    let message = v["error"]["message"].as_str().unwrap();
    assert!(message.contains("did not answer"), "{v}");
}

/// A size at which no text is read is refused before anything is drawn, and
/// the refusal lists the sizes that are read.
#[test]
fn a_size_out_of_reach_is_refused_with_the_sizes_that_work() {
    let (dir, ds) = printed_font();
    let nowhere = dir.path().join("no-such-reader");
    let v = reply(
        &ds,
        &["font", "legibility", "--size", "2"],
        Some(nowhere.to_str().unwrap()),
    );
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"]["code"], "usage", "{v}");
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("--size"),
        "{v}"
    );
}

/// `--features ss01` reads the stylistic set in place of the default forms.
/// The stand-in reader reads every Latin picture as `minimum`, so each misread
/// word names the glyph drawn for its letters. With ss01 on, that glyph is the
/// alternate `m.ss01`, in this font and in its build beside it. The reply says
/// which features were on. A feature that the font has no alternates under is
/// refused, and the refusal names the features that it has.
#[cfg(unix)]
#[test]
fn a_stylistic_set_is_read_in_place_of_the_default_forms() {
    let (dir, ds) = printed_font();
    ok(&ds, &["glyph", "new", "m.ss01", "--advance", "900"]);
    let strokes = r#"[{"id":"s","role":"stem","skeleton":"M 100 0 L 100 500 L 800 500 L 800 0"}]"#;
    ok(
        &ds,
        &["glyph", "set-skeleton", "m.ss01", "--strokes", strokes],
    );
    ok(
        &ds,
        &[
            "glyph",
            "alternate",
            "m.ss01",
            "--of",
            "m",
            "--feature",
            "ss01",
        ],
    );
    let ttf = dir.path().join("Demo.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let reader = stand_in_reader(dir.path());
    // Every glyph drawn for a misread word's letters, and for the letters
    // most often at fault.
    let drawn = |l: &Value| -> Vec<String> {
        let mut all: Vec<String> = l["misread"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|m| m["faults"].as_array().unwrap().clone())
            .flat_map(|f| f["drawn"].as_array().unwrap().clone())
            .chain(
                l["letters_at_fault"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .flat_map(|f| f["drawn"].as_array().unwrap().clone()),
            )
            .map(|g| g.as_str().unwrap().to_owned())
            .collect();
        all.sort();
        all.dedup();
        all
    };
    let words = ["--words", "mummy", "hammer"];
    let plain = ok_read_by(
        &ds,
        &["font", "legibility", words[0], words[1], words[2]],
        &reader,
    );
    assert!(plain.get("features").is_none(), "{plain}");
    assert!(drawn(&plain).contains(&"m".to_owned()), "{plain}");
    assert!(!drawn(&plain).contains(&"m.ss01".to_owned()), "{plain}");

    let set = ok_read_by(
        &ds,
        &[
            "font",
            "legibility",
            words[0],
            words[1],
            words[2],
            "--features",
            "ss01",
            "--against",
            ttf.to_str().unwrap(),
        ],
        &reader,
    );
    assert_eq!(set["features"], serde_json::json!(["ss01"]), "{set}");
    assert!(drawn(&set).contains(&"m.ss01".to_owned()), "{set}");
    assert!(!drawn(&set).contains(&"m".to_owned()), "{set}");
    let theirs = &set["against"];
    assert_eq!(theirs["features"], serde_json::json!(["ss01"]), "{theirs}");

    let v = reply(
        &ds,
        &["font", "legibility", "--features", "ss05"],
        Some(reader.to_str().unwrap()),
    );
    assert_eq!(v["ok"], false, "{v}");
    let error = v["error"].to_string();
    assert!(error.contains("ss05"), "{v}");
    assert!(error.contains("ss01"), "{v}");
}

/// A stand-in reader for `font legibility` that reads each picture as the
/// text that its name shows (`f0-w3-minimum`, `f0-c2-p0-qzlk`, `f0-x0-p0-alb`).
/// Read alone (`c`), it takes each character of `alone` for the one at the
/// same place in `as_`. Read in a word of context (`x`), it takes each
/// character of `in_context` for the one in `context_as`. It misreads so in
/// the fonts whose pictures `fonts` matches: `f0` for ours alone, `f[0-9]*`
/// for every font, the system fonts that check a misreading among them.
#[cfg(unix)]
fn reader_alone_and_in_context(
    dir: &Path,
    fonts: &str,
    (alone, as_): (&str, &str),
    (in_context, context_as): (&str, &str),
) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("reader-in-context.sh");
    std::fs::write(
        &script,
        format!(
            r#"#!/bin/sh
pictures=""
while [ $# -gt 0 ]; do
  case "$1" in
    --languages) shift 2 ;;
    --timeout) shift 2 ;;
    --warm) shift ;;
    *) pictures="$pictures
$1"; shift ;;
  esac
done
IFS='
'
for picture in $pictures; do
  name=$(basename "$picture" .png)
  text=$(printf '%s' "$name" | sed -E 's/^f[0-9]+-(w[0-9]+|[cx][0-9]+-p[0-9]+)-//')
  case "$name" in
    {fonts}-c[0-9]*-p[0-9]*) text=$(printf '%s' "$text" | tr '{alone}' '{as_}') ;;
    {fonts}-x[0-9]*-p[0-9]*) text=$(printf '%s' "$text" | tr '{in_context}' '{context_as}') ;;
  esac
  printf '{{"width":100,"height":20,"lines":[{{"text":"%s","box":[0,0,100,20]}}]}}
' "$text"
done
"#
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// A character misread alone is read once more between two letters of its
/// script that read right alone, in a word that makes no sense. Read right
/// there, it counts as read: `l` taken for `1` alone is a look-alike that a
/// person tells apart by the letters around it. A character misread in the
/// word too (`q` taken for `g`) stays misread. Why here: a stand-in reader
/// decides what is misread where, which no real recogniser can be made to do.
#[cfg(unix)]
#[test]
fn a_character_misread_alone_but_read_in_a_word_of_its_script_counts_as_read() {
    let (dir, ds) = printed_font();
    let reader = reader_alone_and_in_context(dir.path(), "f0", ("lq", "1g"), ("q", "g"));
    let l = ok_read_by(&ds, &["font", "legibility", "--size", "24"], &reader);
    let characters = &l["characters"];
    let listed = |key: &str| -> Vec<String> {
        characters[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|m| m["character"].as_str().unwrap().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    assert_eq!(listed("read_in_context"), ["l"], "{characters}");
    assert_eq!(listed("misread"), ["q"], "{characters}");
    // The context counts in the score; the score alone keeps the miss.
    let (score, alone) = (
        characters["score"].as_f64().unwrap(),
        characters["alone_score"].as_f64().unwrap(),
    );
    assert!(score > alone, "{characters}");
    // The next step points at the character that no context reads.
    assert!(
        l["next_step"].as_str().unwrap().contains("`q`"),
        "{}",
        l["next_step"]
    );
}

/// A character that the reader misreads in our font and in the system's own
/// font for its script is the reader's blind spot, not the font's fault: the
/// reply lists it apart and the score leaves it out. Why here: a stand-in
/// reader decides what is misread in which font, which no real recogniser
/// can be made to do.
#[cfg(unix)]
#[test]
fn a_character_the_reader_misreads_in_a_system_font_too_is_set_apart() {
    let has_check_font = [
        "/System/Library/Fonts/Helvetica.ttc",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ]
    .iter()
    .any(|p| Path::new(p).is_file());
    if !has_check_font {
        eprintln!("no system font to check a misreading against here");
        return;
    }
    let (dir, ds) = printed_font();
    let theirs_too = reader_alone_and_in_context(dir.path(), "f[0-9]*", ("q", "g"), ("q", "g"));
    let l = ok_read_by(&ds, &["font", "legibility", "--size", "24"], &theirs_too);
    let characters = &l["characters"];
    assert_eq!(
        listed_in(characters, "reader_cannot_tell"),
        ["q"],
        "{characters}"
    );
    assert!(listed_in(characters, "misread").is_empty(), "{characters}");
    assert_eq!(characters["score"].as_f64(), Some(1.0), "{characters}");

    // Misread in our font alone, the character stays the font's fault.
    let ours_only = reader_alone_and_in_context(dir.path(), "f0", ("q", "g"), ("q", "g"));
    let l = ok_read_by(&ds, &["font", "legibility", "--size", "24"], &ours_only);
    let characters = &l["characters"];
    assert_eq!(listed_in(characters, "misread"), ["q"], "{characters}");
    assert!(
        listed_in(characters, "reader_cannot_tell").is_empty(),
        "{characters}"
    );
}

/// The characters that a list of the reply's character reading names.
#[cfg(unix)]
fn listed_in(characters: &Value, key: &str) -> Vec<String> {
    characters[key]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|m| m["character"].as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// A stand-in reader that reads each picture as the text that its name shows
/// (`glyph review` names its pictures by the text that they set). When `from`
/// and `to` are given, it swaps `from` for `to`. So it acts as a reader that
/// reads correctly, or as one that takes one letter for another, with no
/// recogniser needed. Every call is recorded in `calls`.
#[cfg(unix)]
fn reader_of_names(dir: &Path, name: &str, swap: Option<(char, char)>, calls: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join(format!("{name}.sh"));
    let swap = swap.map_or_else(String::new, |(from, to)| {
        format!("text=$(printf '%s' \"$text\" | tr '{from}' '{to}')")
    });
    std::fs::write(
        &script,
        format!(
            r#"#!/bin/sh
pictures=""
while [ $# -gt 0 ]; do
  case "$1" in
    --languages) shift 2 ;;
    --timeout) shift 2 ;;
    --warm) shift ;;
    *) pictures="$pictures
$1"; shift ;;
  esac
done
echo call >> '{calls}'
IFS='
'
for picture in $pictures; do
  text=$(basename "$picture" .png | sed -E 's/^(w[0-9]+|c[0-9]+-p[0-9]+)-//')
  {swap}
  printf '{{"width":100,"height":20,"lines":[{{"text":"%s","box":[0,0,100,20]}}]}}
' "$text"
done
"#,
            calls = calls.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// `glyph review` run with the reader at `ocr` and the readings kept in
/// `memory`.
#[cfg(unix)]
fn review_read_by(font: &Path, glyph: &str, ocr: &Path, memory: &Path) -> Value {
    let out = loveletter()
        .env("LOVELETTER_OCR", ocr)
        .env("LOVELETTER_READINGS_DIR", memory)
        .arg("--font")
        .arg(font)
        .args(["glyph", "review", glyph])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

#[cfg(unix)]
fn codes(review: &Value) -> Vec<String> {
    review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap().to_owned())
        .collect()
}

/// `glyph review` reports how the glyph reads, in words, beside how it
/// measures. It reads the glyph through the recogniser, in the test words that
/// set it and alone, as `font legibility` does. A glyph that reads correctly
/// carries the verdict and no remark. A glyph that the reader takes for
/// another letter is a finding. The finding lists the words that it was
/// misread in, and the commands that address it. A glyph read once is
/// remembered, so an unchanged glyph asks the reader for nothing.
#[cfg(unix)]
#[test]
fn glyph_review_says_how_the_glyph_reads_and_names_a_misreading() {
    let (dir, ds) = printed_font();
    let calls = dir.path().join("calls");
    let memory = dir.path().join("readings");
    let right = reader_of_names(dir.path(), "right", None, &calls);
    let review = review_read_by(&ds, "s", &right, &memory);
    let l = &review["legibility"];
    assert!(l["skipped"].is_null(), "{l}");
    assert_eq!(l["glyph"], "s");
    assert_eq!(l["size"], 24);
    let said = l["said"].as_str().unwrap();
    assert!(said.starts_with("s reads as s in "), "{said}");
    assert!(said.contains("alone, s reads as s"), "{said}");
    let words = l["words"].as_array().unwrap();
    assert!(
        words.iter().any(|w| w["word"] == "hillside") && words.iter().all(|w| w["right"] == true),
        "{l}"
    );
    assert!(
        codes(&review).iter().all(|c| !c.starts_with("misread")),
        "{review}"
    );
    // Asked again with nothing changed, the reader is not started.
    let before = std::fs::read_to_string(&calls).unwrap();
    review_read_by(&ds, "s", &right, &memory);
    assert_eq!(std::fs::read_to_string(&calls).unwrap(), before);

    // A reader that takes s for 3. In words, it is a finding that a person
    // reading the text would notice. Alone, it is polish.
    let threes = reader_of_names(dir.path(), "threes", Some(('s', '3')), &calls);
    let review = review_read_by(&ds, "s", &threes, &memory);
    let l = &review["legibility"];
    assert!(
        l["said"]
            .as_str()
            .unwrap()
            .contains("s read as 3 in hillside"),
        "{l}"
    );
    let finding = |code: &str| {
        review["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["code"] == code)
            .cloned()
            .unwrap_or_else(|| panic!("no {code} in {review}"))
    };
    let words = finding("misread_in_words");
    assert_eq!(words["severity"], "medium");
    let message = words["message"].as_str().unwrap();
    assert!(
        message.starts_with("the text recogniser misreads `s` in ")
            && message.contains("s read as 3 in hillside"),
        "{message}"
    );
    let fix = words["fix"].as_str().unwrap();
    assert!(
        fix.contains("glyph set-skeleton s") && fix.contains("font legibility"),
        "{fix}"
    );
    assert_eq!(finding("misread_alone")["severity"], "low");
    // Worst first: the misreading comes before the low remarks.
    let first_low = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .position(|f| f["severity"] == "low")
        .unwrap();
    let misread = codes(&review)
        .iter()
        .position(|c| c == "misread_in_words")
        .unwrap();
    assert!(misread < first_low, "{review}");
}

/// Where nothing can be read, the review still answers, with the reason in
/// words and what to do. The reason can be no reader on this machine, a Mac
/// whose screen is locked (the reader states so and exits 3), or a glyph that
/// no test word sets.
#[cfg(unix)]
#[test]
fn glyph_review_without_a_reading_says_why_and_still_reviews() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, ds) = printed_font();
    let memory = dir.path().join("readings");
    let review = review_read_by(&ds, "s", &dir.path().join("no-reader"), &memory);
    let l = &review["legibility"];
    assert!(
        l["skipped"]
            .as_str()
            .unwrap()
            .contains("no text recogniser is available"),
        "{l}"
    );
    assert!(
        l["hint"].as_str().unwrap().contains("LOVELETTER_OCR"),
        "{l}"
    );
    assert!(l["said"].as_str().unwrap().starts_with("not read: "), "{l}");
    assert!(review["findings"].is_array(), "{review}");
    assert!(
        codes(&review).iter().all(|c| !c.starts_with("misread")),
        "{review}"
    );

    let locked = dir.path().join("locked.sh");
    std::fs::write(
        &locked,
        "#!/bin/sh\necho \"Apple Vision does not read while this Mac's screen is locked\" >&2\n\
         echo '{\"state\":\"stopped\",\"reason\":\"locked\"}' >&2\nexit 3\n",
    )
    .unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    let l = review_read_by(&ds, "s", &locked, &memory)["legibility"].clone();
    assert!(
        l["skipped"]
            .as_str()
            .unwrap()
            .contains("does not read while this Mac's screen is locked"),
        "{l}"
    );
    assert!(l["hint"].as_str().unwrap().contains("unlocked"), "{l}");

    let calls = dir.path().join("calls");
    let right = reader_of_names(dir.path(), "right", None, &calls);
    let l = review_read_by(&ds, "period", &right, &memory)["legibility"].clone();
    assert!(
        l["skipped"]
            .as_str()
            .unwrap()
            .starts_with("no test word sets `period`"),
        "{l}"
    );
    assert!(
        !calls.exists(),
        "the reader was started for nothing to read"
    );
}
