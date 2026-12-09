//! Blackbox UI test: Font › Blind Reading… writes sheets of characters for
//! a reader who reads by eye, as `font reading sheets` writes them, and
//! scores the reader's answers, as `font reading score` scores them. The
//! sheet refuses to write without characters and to score without answers.
//! It writes the font beside itself one change ago, says where the sheets
//! are and gives the reader's brief. Then it scores a reader who misread
//! one character of the font's set. The app writes the key that the CLI
//! writes for the same font and seed, and its score is the CLI's.
//!
//! The sheet then reads its sheets with the reader that the settings keep,
//! as `font reading read` reads them, and scores that read together with a
//! second read, as `font reading score` scores several folders. It writes
//! the sheets of a change named by its number, as `font reading sheets
//! --change` writes them. Last, it starts a slow read of those sheets and
//! closes: Close stops the read before the reader answers, every process
//! of the read ends (the command, the reader and what the reader started),
//! and the settings keep the reader typed, as `settings set reader` keeps
//! it. The test's reader does not read the pictures: it prints the answers
//! that the test wrote from the CLI's key.
//!
//! The dialog opens with the keyboard in the characters field, and Tab
//! walks its fields in the order in which they stand.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

const CHARACTERS: &str = "abcdefghijklmnop";
/// How long the slow reader waits before it answers: longer than the rest
/// of the scenario, so that only a stop ends it in time.
const SLOW_READER_SECONDS: u64 = 47;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The answers to one set, as a reader writes them: one line per row, its
/// number, a tab, then its characters. `swap` writes the second character
/// of the first row in place of the first.
fn answers(key: &Value, set: usize, swap: bool) -> String {
    key["sets"][set]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut row: Vec<char> = row.as_str().unwrap().chars().collect();
            if swap && i == 0 {
                row[0] = row[1];
            }
            format!("{}\t{}\n", i + 1, row.into_iter().collect::<String>())
        })
        .collect()
}

/// A reader for the test, as a shell script: it prints the answers that
/// `oracle/<sheets folder>/<set>/<sheet>.txt` holds for the sheet that it is
/// given. Returns the command that runs it.
#[cfg(unix)]
fn oracle_reader(dir: &Path, oracle: &Path) -> String {
    let script = dir.join("reader.sh");
    std::fs::write(
        &script,
        format!(
            r#"set -e
set_dir=$(dirname "$LOVELETTER_SHEET")
root=$(basename "$(dirname "$set_dir")")
cat "{}/$root/$(basename "$set_dir")/$(basename "$LOVELETTER_SHEET" .png).txt"
"#,
            oracle.display()
        ),
    )
    .unwrap();
    format!("sh '{}'", script.display())
}

/// A reader that waits [`SLOW_READER_SECONDS`] before it runs `reader`. It
/// starts a child, which starts the wait, and writes the numbers of the
/// command that runs it, itself, the child and the wait to `pids`, so that
/// the scenario can check that each of them ends.
#[cfg(unix)]
fn slow_reader(reader: &str, pids: &Path) -> String {
    let pids = pids.display();
    format!(
        "( sleep {SLOW_READER_SECONDS} & echo $! >> '{pids}'; wait ) & echo \"$PPID $$ $!\" >> '{pids}'; wait; {reader}"
    )
}

/// The same reader as a batch file. `findstr "^"` takes the brief from
/// the input, and `type` prints the answers' bytes as they are.
#[cfg(windows)]
fn oracle_reader(dir: &Path, oracle: &Path) -> String {
    let script = dir.join("reader.cmd");
    std::fs::write(
        &script,
        format!(
            "@echo off\r\n\
             setlocal\r\n\
             for %%I in (\"%LOVELETTER_SHEET%\") do set \"name=%%~nI\"\r\n\
             for %%I in (\"%LOVELETTER_SHEET%\") do for %%J in (\"%%~dpI.\") do set \"set_folder=%%~nxJ\"\r\n\
             for %%I in (\"%LOVELETTER_SHEET%\") do for %%J in (\"%%~dpI..\") do set \"root=%%~nxJ\"\r\n\
             findstr \"^\" >nul\r\n\
             type \"{}\\%root%\\%set_folder%\\%name%.txt\"\r\n",
            oracle.display()
        ),
    )
    .unwrap();
    format!("call \"{}\"", script.display())
}

/// The same slow reader in PowerShell, which can name the processes: the
/// command that runs the reader (the loveletter command), the shell that
/// it started, PowerShell itself, and a second PowerShell that waits.
#[cfg(windows)]
fn slow_reader(reader: &str, pids: &Path) -> String {
    let script = pids.with_extension("ps1");
    std::fs::write(
        &script,
        format!(
            "$me = Get-CimInstance Win32_Process -Filter \"ProcessId=$PID\"\r\n\
             $shell = $me.ParentProcessId\r\n\
             $command = (Get-CimInstance Win32_Process -Filter \"ProcessId=$shell\").ParentProcessId\r\n\
             $wait = Start-Process -FilePath powershell.exe -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds {SLOW_READER_SECONDS}' -WindowStyle Hidden -PassThru\r\n\
             Add-Content -Path '{}' -Value \"$command $shell $PID $($wait.Id)\"\r\n\
             Wait-Process -Id $wait.Id\r\n",
            pids.display()
        ),
    )
    .unwrap();
    format!(
        "powershell -NoProfile -ExecutionPolicy Bypass -File \"{}\" & {reader}",
        script.display()
    )
}

/// Write the oracle's answers for the sheets in `folder` from its key: the
/// font's set with its first two characters swapped, the reference right.
fn write_oracle(oracle: &Path, folder: &Path) {
    let key: Value =
        serde_json::from_str(&std::fs::read_to_string(folder.join("key.json")).unwrap()).unwrap();
    let root = oracle.join(folder.file_name().unwrap());
    for (i, set) in key["sets"].as_array().unwrap().iter().enumerate() {
        let dir = root.join(set["folder"].as_str().unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("sheet-01.txt"),
            answers(&key, i, set["role"] == "font"),
        )
        .unwrap();
    }
}

#[test]
fn blind_reading_writes_and_scores_as_font_reading_does() {
    let dir = tempfile::tempdir().unwrap();
    // A font with one change in its history, so that it can be read beside
    // itself as it stood before that change.
    let ds = loveletter_ui_blackbox::made_font(
        &dir.path().join("font"),
        "Demo",
        "latin-basic",
        &[&["glyph", "derive", "--all"]],
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    // A second change, to read by its number: o drawn as a smaller ring.
    cli_ok(
        Some(&ds),
        &[
            "glyph",
            "set-skeleton",
            "o",
            "--strokes",
            r#"[{"id":"bowl","role":"bowl","skeleton":"arc(250,250,120,120,0,360)"}]"#,
        ],
    );
    let sheets = dir.path().join("sheets");
    let shown = leak(sheets.display().to_string());

    // What the CLI writes, and what it scores for a reader who misread one
    // character of the font's set.
    let written = cli_ok(
        Some(&ds),
        &[
            "font", "reading", "sheets", "--before", "1", "--out", shown, "--seed", "3", "--",
            CHARACTERS,
        ],
    );
    let sets: Vec<(String, usize)> = written["sets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["folder"].as_str().unwrap().to_owned(),
                s["sheets"].as_array().unwrap().len(),
            )
        })
        .collect();
    let sets: Vec<(&str, usize)> = sets.iter().map(|(f, n)| (f.as_str(), *n)).collect();
    let line = ids::reading_written_line(
        written["characters"].as_u64().unwrap() as usize,
        shown,
        &sets,
        written["not_drawn"].as_str().unwrap(),
        written["no_reference"].as_str().unwrap(),
    );
    let brief = written["reader_brief"].as_str().unwrap().to_owned();
    let key: Value =
        serde_json::from_str(&std::fs::read_to_string(sheets.join("key.json")).unwrap()).unwrap();
    let font_answers = dir.path().join("a.txt");
    let reference_answers = dir.path().join("b.txt");
    std::fs::write(&font_answers, answers(&key, 0, true)).unwrap();
    std::fs::write(&reference_answers, answers(&key, 1, false)).unwrap();
    let scored = cli_ok(
        None,
        &[
            "font",
            "reading",
            "score",
            shown,
            "--font-answers",
            font_answers.to_str().unwrap(),
            "--reference-answers",
            reference_answers.to_str().unwrap(),
        ],
    );
    assert_eq!(scored["comparison"]["faults"].as_array().unwrap().len(), 1);
    let scored: loveletter_format::ReadingScoreRun = serde_json::from_value(scored).unwrap();
    let result = ids::reading_score_lines(&scored).join("\n");

    // What the CLI reads with the reader, and what it scores for that read
    // together with a second read of some of the characters.
    let oracle = dir.path().join("oracle");
    let reader = oracle_reader(dir.path(), &oracle);
    write_oracle(&oracle, &sheets);
    let read = cli_ok(
        None,
        &["font", "reading", "read", shown, "--reader", &reader],
    );
    let read: loveletter_format::ReadingReadRun = serde_json::from_value(read).unwrap();
    assert_eq!(read.read.len(), 2, "{read:?}");
    let read_result = ids::reading_read_lines(&read).join("\n");
    let second = dir.path().join("second");
    let second_shown = leak(second.display().to_string());
    cli_ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            "--before",
            "1",
            "--out",
            second_shown,
            "--seed",
            "4",
            "--",
            "abcdefgh",
        ],
    );
    write_oracle(&oracle, &second);
    cli_ok(
        None,
        &["font", "reading", "read", second_shown, "--reader", &reader],
    );
    let together = cli_ok(None, &["font", "reading", "score", shown, second_shown]);
    assert!(together["reads"]["confirmed"].is_array(), "{together}");
    let together: loveletter_format::ReadingScoreRun = serde_json::from_value(together).unwrap();
    let together_result = ids::reading_score_lines(&together).join("\n");

    // What the CLI writes for the change by its number.
    let history = cli_ok(Some(&ds), &["history"])["entries"].clone();
    let o_change = history
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["summary"] == "edit strokes of o")
        .unwrap()["id"]
        .to_string();
    let o_change = leak(o_change);
    let change = dir.path().join("change");
    let change_shown = leak(change.display().to_string());
    let changed = cli_ok(
        Some(&ds),
        &[
            "font",
            "reading",
            "sheets",
            "--change",
            o_change,
            "--sample",
            "3",
            "--out",
            change_shown,
            "--seed",
            "5",
        ],
    );
    let changed: loveletter_format::ReadingSheetsRun = serde_json::from_value(changed).unwrap();
    let change_sets: Vec<(&str, usize)> = changed
        .sets
        .iter()
        .map(|s| (s.folder.as_str(), s.sheets.len()))
        .collect();
    let change_line = format!(
        "{}\n{}",
        ids::reading_written_line(
            changed.characters,
            change_shown,
            &change_sets,
            &changed.not_drawn,
            &changed.no_reference,
        ),
        ids::reading_change_line(changed.change.as_ref().unwrap())
    );
    let change_sheets: usize = changed.sets.iter().map(|s| s.sheets.len()).sum();
    // The answers that a read of the change would save, had Close not
    // stopped it. The app writes the same key, so they fit its sheets.
    write_oracle(&oracle, &change);
    let reader_pids: PathBuf = dir.path().join("reader-pids");
    let slow_reader = slow_reader(&reader, &reader_pids);
    std::fs::remove_dir_all(&change).unwrap();
    // The reader that the settings keep, which the sheet starts with.
    cli_ok(None, &["settings", "set", "reader", &reader]);
    // The app writes the sheets again, into a folder that is gone.
    std::fs::remove_dir_all(&sheets).unwrap();

    let mut steps = vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_BLIND_READING),
        Step::ExpectPresent(ids::READING_SHEET),
        // The keyboard starts in the characters field, and Tab walks the
        // fields in the order in which they stand; Shift-Tab walks back.
        Step::ExpectFocused(ids::READING_WHAT_VALUE),
        Step::Focus(ids::READING_SIZE),
        Step::ExpectFocused(ids::READING_SIZE),
        Step::Key("tab"),
        Step::ExpectFocused(ids::READING_SEED),
        Step::Key("tab"),
        Step::ExpectFocused(ids::READING_FOLDER),
        Step::Key("shift+tab"),
        Step::ExpectFocused(ids::READING_SEED),
    ];
    // On Linux, Tab stops at every control that can act, as GNOME has it,
    // and so does macOS with keyboard navigation on (the VM turns it on):
    // the walk goes through the whole dialog and back to its top.
    let full_walk = Platform::current() == Platform::Linux
        || (Platform::current() == Platform::MacOs
            && loveletter_ui_blackbox::full_keyboard_access());
    if full_walk {
        steps.push(Step::Focus(ids::READING_WHAT_VALUE));
    }
    for id in [
        ids::READING_BESIDE,
        ids::READING_SIZE,
        ids::READING_SEED,
        ids::READING_FOLDER,
        ids::READING_FOLDER_CHOOSE,
        ids::READING_WRITE,
        ids::READING_READER,
        ids::READING_READ,
        ids::READING_SCORE_FOLDER,
        ids::READING_SCORE_FOLDER_CHOOSE,
        ids::READING_CONTROL_FOLDER,
        ids::READING_CONTROL_FOLDER_CHOOSE,
        ids::READING_FONT_ANSWERS,
        ids::READING_FONT_ANSWERS_CHOOSE,
        ids::READING_REFERENCE_ANSWERS,
        ids::READING_REFERENCE_ANSWERS_CHOOSE,
        ids::READING_SCORE,
        ids::READING_CLOSE,
        ids::READING_WHAT,
        ids::READING_WHAT_VALUE,
    ] {
        if full_walk {
            steps.push(Step::Key("tab"));
            steps.push(Step::ExpectFocused(id));
        }
    }
    steps.extend([
        Step::ExpectValue(ids::READING_READER, reader.clone()),
        // A screen reader reads every control by words for people.
        Step::ExpectNotHeard(ids::READING_WHAT),
        Step::ExpectNotHeard(ids::READING_WHAT_VALUE),
        Step::ExpectNotHeard(ids::READING_SAMPLE),
        Step::ExpectNotHeard(ids::READING_BESIDE),
        Step::ExpectNotHeard(ids::READING_BESIDE_VALUE),
        Step::ExpectNotHeard(ids::READING_REFERENCE_ONLY),
        Step::ExpectNotHeard(ids::READING_FOLDER),
        Step::ExpectNotHeard(ids::READING_FOLDER_CHOOSE),
        Step::ExpectNotHeard(ids::READING_READER),
        Step::ExpectNotHeard(ids::READING_READ),
        Step::ExpectNotHeard(ids::READING_CONTROL_FOLDER),
        Step::ExpectNotHeard(ids::READING_SCORE),
        Step::ExpectNotHeard(ids::READING_CLOSE),
        // The sample serves only a change.
        Step::ExpectEnabled(ids::READING_SAMPLE, false),
        // Nothing to read yet: the sheet says what to give.
        Step::Press(ids::READING_WRITE),
        Step::ExpectValue(
            ids::READING_STATUS,
            "Type the characters to read, choose a file of them, or name a set.".into(),
        ),
        Step::Set(ids::READING_WHAT_VALUE, CHARACTERS.into()),
        Step::Set(ids::READING_BESIDE, ids::reading_beside_before().into()),
        Step::Set(ids::READING_BESIDE_VALUE, "1".into()),
        Step::Set(ids::READING_SEED, "3".into()),
        Step::Set(ids::READING_FOLDER, shown.into()),
        Step::Press(ids::READING_WRITE),
        Step::AwaitValue(ids::READING_WRITTEN, line),
        Step::ExpectValue(ids::READING_BRIEF, brief),
        Step::ExpectValue(ids::READING_SCORE_FOLDER, shown.into()),
        // No answers yet: the sheet says what to give.
        Step::Press(ids::READING_SCORE),
        Step::ExpectValue(
            ids::READING_STATUS,
            "Read the sheets first, or give the answers to the font's sheets, the reference's, or both."
                .into(),
        ),
        Step::Set(
            ids::READING_FONT_ANSWERS,
            font_answers.display().to_string(),
        ),
        Step::Set(
            ids::READING_REFERENCE_ANSWERS,
            reference_answers.display().to_string(),
        ),
        Step::Press(ids::READING_SCORE),
        Step::AwaitValue(ids::READING_SCORE_RESULT, result),
        // Read Sheets: without a reader, the sheet says what to name; with
        // one, it reads the sheets, saves the answers and scores them.
        Step::Set(ids::READING_READER, String::new()),
        Step::Press(ids::READING_READ),
        Step::ExpectValue(
            ids::READING_STATUS,
            "Name the command that reads a sheet.".into(),
        ),
        Step::Set(ids::READING_READER, reader.clone()),
        Step::Press(ids::READING_READ),
        Step::AwaitValue(ids::READING_SCORE_RESULT, read_result),
        // Score with no answer files and a second read: both reads together.
        Step::Set(ids::READING_FONT_ANSWERS, String::new()),
        Step::Set(ids::READING_REFERENCE_ANSWERS, String::new()),
        Step::Set(ids::READING_CONTROL_FOLDER, second_shown.into()),
        Step::Press(ids::READING_SCORE),
        Step::AwaitValue(ids::READING_SCORE_RESULT, together_result),
        // The characters of a change, by its number: the sample is on and
        // Changes ago is off.
        Step::Set(ids::READING_WHAT, ids::reading_what_change().into()),
        Step::ExpectEnabled(ids::READING_SAMPLE, true),
        Step::Set(ids::READING_WHAT_VALUE, o_change.into()),
        Step::Set(ids::READING_SAMPLE, "3".into()),
        Step::Set(ids::READING_BESIDE, ids::reading_beside_none().into()),
        Step::Set(ids::READING_SEED, "5".into()),
        Step::Set(ids::READING_FOLDER, change_shown.into()),
        Step::Press(ids::READING_WRITE),
        Step::AwaitValue(ids::READING_WRITTEN, change_line),
        // A slow read of the change's sheets counts the sheets that have
        // answers. Close stops it.
        Step::Set(ids::READING_READER, slow_reader.clone()),
        Step::Press(ids::READING_READ),
        Step::AwaitValue(
            ids::READING_STATUS,
            ids::reading_read_progress(0, change_sheets),
        ),
        Step::AwaitFile(reader_pids.clone()),
        Step::Press(ids::READING_CLOSE),
        Step::ExpectGone(ids::READING_SHEET),
        // The read stopped whole while the app runs on: the command, the
        // reader and what the reader started have all ended.
        Step::ExpectProcessesGone(reader_pids),
    ]);
    run(&Scenario {
        name: "blind_reading",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // The app wrote the key that the CLI wrote: the same characters in the
    // same places of each set. It changed nothing in the font.
    let rows = |key: &Value| -> Vec<Value> {
        key["sets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["rows"].clone())
            .collect()
    };
    let app_key: Value =
        serde_json::from_str(&std::fs::read_to_string(sheets.join("key.json")).unwrap()).unwrap();
    assert_eq!(rows(&app_key), rows(&key));
    assert_eq!(cli_ok(Some(&ds), &["history"])["entries"], history);
    // The app's read saved the answers that the CLI's read saved.
    assert_eq!(
        std::fs::read_to_string(sheets.join("answers/a/sheet-01.txt")).unwrap(),
        answers(&key, 0, true)
    );
    assert!(change.join("key.json").is_file());
    // The settings keep the reader that the sheet read with last.
    assert_eq!(
        cli_ok(None, &["settings", "show"])["reader"],
        Value::from(slow_reader)
    );
    // Close stopped the slow read: no sheet of the change has answers, and
    // no process of the read is left to write any.
    assert_eq!(ids::reading_sheets_answered(&change), 0);
}
