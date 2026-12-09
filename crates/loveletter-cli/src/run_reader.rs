//! `font reading read`: hand each sheet of a blind read to a reader command
//! that the person names, save the reader's answers beside the sheets, and
//! score them. loveletter ships no reader of its own. The reader is any
//! command that reads a picture and prints text, such as the command-line
//! tool of a language model.
//!
//! loveletter runs the command through the platform's shell (`sh -c`; on
//! Windows `cmd /C`, where the command names the sheet as
//! `%LOVELETTER_SHEET%`), once per sheet and several sheets at a time. The
//! command gets the brief and the sheet's path on its standard input, and
//! the same in its environment. It prints its answers on standard output,
//! one line per row. loveletter tries a sheet once more
//! when the reader fails on it, prints no answer for its rows, or takes
//! longer than the time allowed, and then reports it. The answers of each
//! sheet are saved as soon as they come. A run that stops therefore loses
//! nothing, and a later run reads only the sheets that have no answers yet.
//!
//! Each reader runs in a process group of its own (on Windows, a job
//! object), so that loveletter stops the reader and everything it started
//! at once. loveletter stops its readers and ends the run when it is
//! interrupted (Ctrl-C, SIGTERM, SIGHUP; on Windows Ctrl-C, Ctrl-Break and
//! the closing of the console), and with --stop-when-input-closes when its
//! input closes. The apps pass that flag and hold the input open while a
//! read runs, so a read ends with the app that started it, whether the app
//! closes the window, quits or crashes.

use std::collections::{HashSet, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use loveletter_font::blind_reading::{self, ANSWERS_FOLDER, Answers, KEY_FILE, KeySet, ReadingKey};
use loveletter_font::{Error, ErrorCode, Result, Settings};
use loveletter_process::stop_request::{self, StopRequest};
use loveletter_process::{shell, tree};
use schemars::JsonSchema;
use serde::Serialize;

use crate::reading_sheets::ReadingScore;

/// What `font reading read` was asked for.
pub(crate) struct ReadAsk<'a> {
    pub dir: &'a Path,
    /// The reader named with --reader; else the one saved in the settings.
    pub reader: Option<&'a str>,
    /// How many sheets to read at once.
    pub parallel: usize,
    /// How long the reader may take over one sheet.
    pub timeout: f64,
    /// Read every sheet again, replacing the answers saved.
    pub again: bool,
    /// Stop the read when the standard input closes.
    pub stop_when_input_closes: bool,
}

/// What `font reading read` replies.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ReadingRead {
    /// The reader command that read the sheets.
    pub reader: String,
    /// Where the reader came from: `given` (--reader) or `settings`
    /// (`settings set reader`).
    pub reader_from: String,
    /// How many sheets the folder holds, in every set.
    pub sheets: usize,
    /// The sheets read in this run, in order.
    pub read: Vec<SheetRead>,
    /// Sheets whose answers an earlier run saved; they were not read again.
    pub already_read: usize,
    /// Sheets that the reader could not read, even on a second try. Their
    /// rows count neither way in the score.
    pub failed: Vec<SheetFailed>,
    /// The folder that holds the saved answers: one folder per set, one text
    /// file per sheet.
    pub answers: String,
    /// How long the run took, in seconds.
    pub seconds: f64,
    /// The score of every answer saved in the folder, as `font reading score
    /// <dir>` gives it; `null` when no sheet has answers yet.
    pub score: Option<ReadingScore>,
    pub next_step: String,
}

/// A sheet that the reader read.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SheetRead {
    /// The picture, as `<set folder>/sheet-01.png`.
    pub sheet: String,
    /// The rows that the sheet holds, `9-16`.
    pub rows: String,
    /// How many of those rows the reader answered.
    pub answered_rows: usize,
    /// 1, or 2 when the first try failed.
    pub tries: usize,
    /// What went wrong on the first try, in words, when it failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_try_failed: Option<String>,
    /// How long the try that read it took, in seconds.
    pub seconds: f64,
}

/// A sheet that the reader could not read.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SheetFailed {
    /// The picture, as `<set folder>/sheet-01.png`.
    pub sheet: String,
    /// The rows that the sheet holds, `9-16`.
    pub rows: String,
    pub tries: usize,
    /// What went wrong on the last try, in words.
    pub why: String,
}

/// One sheet to read.
struct Job<'k> {
    set: &'k KeySet,
    picture: PathBuf,
    /// `a/sheet-01.png`.
    shown: String,
    answers: PathBuf,
    first_row: usize,
    last_row: usize,
}

/// What became of one sheet.
enum Outcome {
    Read(SheetRead),
    Failed(SheetFailed),
    /// The run stopped before the sheet was read.
    Stopped,
}

/// How many tries a sheet gets.
const TRIES: usize = 2;
/// How much of the reader's error output a failure quotes, at most.
const QUOTED: usize = 400;
/// How often the run looks whether a reader has finished.
const POLL: Duration = Duration::from_millis(50);

/// Set when the input closed under --stop-when-input-closes.
static INPUT_CLOSED: AtomicBool = AtomicBool::new(false);

/// Why the run stopped early.
#[derive(Debug, Clone, Copy)]
enum Stopped {
    /// The person, the terminal or another program asked it to stop.
    Asked(StopRequest),
    /// The program that started it closed its input.
    InputClosed,
}

/// Why the run stops early, or `None` while it runs.
fn stopped() -> Option<Stopped> {
    stop_request::requested().map(Stopped::Asked).or_else(|| {
        INPUT_CLOSED
            .load(Ordering::SeqCst)
            .then_some(Stopped::InputClosed)
    })
}

fn stopping() -> bool {
    stopped().is_some()
}

/// Stop the run when the person or the program that started it asks it to
/// stop or, with `input`, closes the input. The readers' threads see the
/// request and stop their readers. Should that stop hang, a second request
/// ends the command at once.
fn watch_for_stop(input: bool) {
    stop_request::watch();
    if input {
        watch_input();
    }
}

/// Stop the run when its input closes. The program that holds the other
/// end of the input (one of the apps, or an agent's tool) closes it when it
/// goes away: by choice, by quitting or by crashing. Whatever comes on the
/// input is read and dropped.
///
/// The watch is asked for, not guessed from the kind of input. Many tools
/// hand a command an empty pipe and close it at once, and that means no
/// input, not a request to stop; a pipe that an app holds open looks the
/// same until it closes.
fn watch_input() {
    std::thread::spawn(|| {
        let mut input = std::io::stdin().lock();
        let mut buffer = [0u8; 1024];
        loop {
            match input.read(&mut buffer) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                // An input that cannot be read cannot tell that it closed.
                Err(_) => return,
            }
        }
        INPUT_CLOSED.store(true, Ordering::SeqCst);
    });
}

/// The error of a run that stopped early. `left` counts the sheets that
/// still have no answers.
fn stopped_error(why: Stopped, dir: &Path, left: usize) -> Error {
    let cause = match why {
        Stopped::InputClosed => "the program that started it closed its input",
        Stopped::Asked(StopRequest::Interrupt) => "it was interrupted (Ctrl-C)",
        Stopped::Asked(StopRequest::Terminate) if cfg!(windows) => {
            "it was asked to stop (Ctrl-Break)"
        }
        Stopped::Asked(StopRequest::Terminate) => "it was asked to stop (SIGTERM)",
        Stopped::Asked(StopRequest::HangUp) if cfg!(windows) => "its console closed",
        Stopped::Asked(StopRequest::HangUp) => "its terminal closed (SIGHUP)",
    };
    let sheets = if left == 1 {
        "the 1 sheet that has none".to_owned()
    } else {
        format!("the {left} sheets that have none")
    };
    let mut hint = format!(
        "loveletter stopped every reader it had started. The answers already read are saved, and `font reading read {}` reads {sheets}.",
        dir.display()
    );
    if matches!(why, Stopped::InputClosed) {
        hint.push_str(" Without --stop-when-input-closes, the input stops nothing.");
    }
    Error::new(
        ErrorCode::Stopped,
        format!("the read stopped before every sheet had answers: {cause}"),
    )
    .with_hint(hint)
}

pub(crate) fn read(ask: &ReadAsk<'_>) -> Result<ReadingRead> {
    let (reader, reader_from) = match ask.reader.map(str::trim) {
        Some(r) if !r.is_empty() => (r.to_owned(), "given"),
        _ => match Settings::load().reader.filter(|r| !r.trim().is_empty()) {
            Some(r) => (r, "settings"),
            None => {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "no reader is named, and none is saved in the settings",
                )
                .with_hint(format!(
                    "Name the command that reads one sheet with --reader, such as `--reader 'my-reader \"{}\"'`, or save one with `settings set reader <command>`.",
                    shell::variable("LOVELETTER_SHEET")
                )));
            }
        },
    };
    if ask.parallel == 0 {
        return Err(Error::new(
            ErrorCode::Validation,
            "--parallel counts the sheets read at once, so it must be at least 1",
        )
        .with_hint("Pass, for example, `--parallel 4`."));
    }
    if !(ask.timeout.is_finite() && ask.timeout > 0.0) {
        return Err(Error::new(
            ErrorCode::Validation,
            "--timeout must be a number of seconds above 0",
        )
        .with_hint("Pass, for example, `--timeout 600` for ten minutes a sheet."));
    }
    let key_path = ask.dir.join(KEY_FILE);
    let text = std::fs::read_to_string(&key_path).map_err(|e| {
        Error::new(
            ErrorCode::NotFound,
            format!("cannot read the key {}: {e}", key_path.display()),
        )
        .with_hint("Name the folder that `font reading sheets --out` wrote.")
    })?;
    let key = ReadingKey::from_json(&text)?;

    let mut jobs = Vec::new();
    let mut total = 0;
    let mut already_read = 0;
    for set in &key.sets {
        let answers_dir = ask.dir.join(ANSWERS_FOLDER).join(&set.folder);
        for sheet in set.sheets(key.rows_per_sheet) {
            total += 1;
            let picture = ask.dir.join(&set.folder).join(&sheet.name);
            if !picture.is_file() {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("the sheet {} is gone", picture.display()),
                )
                .with_hint("Write the sheets again with `font reading sheets`."));
            }
            let answers = answers_dir.join(Path::new(&sheet.name).with_extension("txt"));
            if answers.is_file() && !ask.again {
                already_read += 1;
                continue;
            }
            jobs.push(Job {
                set,
                shown: format!("{}/{}", set.folder, sheet.name),
                picture,
                answers,
                first_row: sheet.first_row,
                last_row: sheet.last_row,
            });
        }
    }

    let started = Instant::now();
    let brief = blind_reading::reader_brief();
    let timeout = Duration::from_secs_f64(ask.timeout);
    let of = jobs.len();
    watch_for_stop(ask.stop_when_input_closes);
    let queue = Mutex::new(jobs.into_iter().collect::<VecDeque<_>>());
    let outcomes: Mutex<Vec<Outcome>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..ask.parallel.min(of) {
            scope.spawn(|| {
                // The queue's lock is taken in a statement of its own: the
                // condition of a `while let` would hold it through the read,
                // and the sheets would be read one at a time.
                while !stopping() {
                    let Some(job) = held(&queue).pop_front() else {
                        break;
                    };
                    let outcome = read_one(&reader, &brief, &job, timeout);
                    if matches!(outcome, Outcome::Stopped) {
                        break;
                    }
                    let mut all = held(&outcomes);
                    all.push(outcome);
                    let detail = match all.last() {
                        Some(Outcome::Read(r)) => format!("read {}", r.sheet),
                        Some(Outcome::Failed(f)) => {
                            format!("could not read {}: {}", f.sheet, f.why)
                        }
                        Some(Outcome::Stopped) | None => String::new(),
                    };
                    loveletter_font::progress::report(loveletter_font::progress::Progress {
                        what: "font reading read",
                        done: all.len(),
                        of,
                        detail,
                    });
                }
            });
        }
    });
    loveletter_font::progress::clear();
    let mut read = Vec::new();
    let mut failed = Vec::new();
    for outcome in outcomes.into_inner().unwrap_or_else(|e| e.into_inner()) {
        match outcome {
            Outcome::Read(r) => read.push(r),
            Outcome::Failed(f) => failed.push(f),
            Outcome::Stopped => {}
        }
    }
    if let Some(why) = stopped() {
        return Err(stopped_error(
            why,
            ask.dir,
            total - already_read - read.len(),
        ));
    }
    read.sort_by(|a, b| a.sheet.cmp(&b.sheet));
    failed.sort_by(|a, b| a.sheet.cmp(&b.sheet));

    let saved = key
        .sets
        .iter()
        .any(|set| !crate::reading_sheets::saved_answer_files(ask.dir, set).is_empty());
    let score = if saved {
        Some(crate::reading_sheets::score(
            &[ask.dir.to_path_buf()],
            &[],
            &[],
        )?)
    } else {
        None
    };
    let dir = ask.dir.display();
    let next_step = match (failed.first(), &score) {
        (Some(first), _) => format!(
            "The reader could not read {} of the {} sheets ({}): {} Fix the reader, then run `font reading read {dir}` again: it reads only the sheets that have no answers yet.",
            failed.len(),
            total,
            failed
                .iter()
                .map(|f| f.sheet.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            first.why,
        ),
        (None, Some(score)) if read.is_empty() => format!(
            "Every sheet has answers from an earlier run, so nothing was read; --again reads them anew. {}",
            score.next_step
        ),
        (None, Some(score)) => score.next_step.clone(),
        (None, None) => format!(
            "The folder holds no sheet to read: write the sheets with `font reading sheets --out {dir}`."
        ),
    };
    Ok(ReadingRead {
        reader,
        reader_from: reader_from.to_owned(),
        sheets: total,
        read,
        already_read,
        failed,
        answers: ask.dir.join(ANSWERS_FOLDER).display().to_string(),
        seconds: round_seconds(started.elapsed()),
        score,
        next_step,
    })
}

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn round_seconds(d: Duration) -> f64 {
    (d.as_secs_f64() * 10.0).round() / 10.0
}

/// Read one sheet: up to [`TRIES`] tries, the answers saved after the first
/// try that answers a row of the sheet.
fn read_one(reader: &str, brief: &str, job: &Job<'_>, timeout: Duration) -> Outcome {
    let rows = format!("{}-{}", job.first_row, job.last_row);
    let mut why = String::new();
    for tries in 1..=TRIES {
        if stopping() {
            return Outcome::Stopped;
        }
        let started = Instant::now();
        let answered = run_reader(reader, brief, job, timeout).and_then(|text| {
            let answered = answered_rows(&text, job);
            if answered == 0 {
                return Err(no_answer(&text, job));
            }
            save(&job.answers, &text)?;
            Ok(answered)
        });
        match answered {
            Ok(answered_rows) => {
                return Outcome::Read(SheetRead {
                    sheet: job.shown.clone(),
                    rows,
                    answered_rows,
                    tries,
                    first_try_failed: (tries > 1).then(|| why.clone()),
                    seconds: round_seconds(started.elapsed()),
                });
            }
            Err(e) => why = e,
        }
    }
    if stopping() {
        return Outcome::Stopped;
    }
    Outcome::Failed(SheetFailed {
        sheet: job.shown.clone(),
        rows,
        tries: TRIES,
        why,
    })
}

/// How many of the sheet's rows the reader's output answers.
fn answered_rows(text: &str, job: &Job<'_>) -> usize {
    let chars: HashSet<char> = job.set.rows.iter().flat_map(|r| r.chars()).collect();
    let mut answers = Answers::default();
    answers.read(text, &chars);
    answers
        .rows
        .keys()
        .filter(|r| (job.first_row..=job.last_row).contains(*r))
        .count()
}

/// Why an output that answers no row of the sheet was refused, quoting its
/// first line.
fn no_answer(text: &str, job: &Job<'_>) -> String {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty());
    match first {
        Some(line) => format!(
            "the reader printed no answer for rows {} to {}; its output began: {}",
            job.first_row,
            job.last_row,
            quoted(line)
        ),
        None => format!(
            "the reader printed nothing for rows {} to {}",
            job.first_row, job.last_row
        ),
    }
}

fn quoted(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(QUOTED) {
        Some((at, _)) => format!("{}\u{2026}", &text[..at]),
        None => text.to_owned(),
    }
}

/// Save the answers of one sheet, written whole or not at all.
fn save(path: &Path, text: &str) -> std::result::Result<(), String> {
    let fail =
        |e: std::io::Error| format!("the answers could not be saved to {}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let part = path.with_extension("txt.part");
    let mut body = text.to_owned();
    if !body.ends_with('\n') {
        body.push('\n');
    }
    std::fs::write(&part, body).map_err(fail)?;
    std::fs::rename(&part, path).map_err(fail)
}

/// Run the reader on one sheet and return what it printed, or why it
/// failed.
fn run_reader(
    reader: &str,
    brief: &str,
    job: &Job<'_>,
    timeout: Duration,
) -> std::result::Result<String, String> {
    let sheet = job.picture.display().to_string();
    let rows = format!("{}-{}", job.first_row, job.last_row);
    let mut command = shell::command(reader);
    command
        .env("LOVELETTER_SHEET", &sheet)
        .env("LOVELETTER_BRIEF", brief)
        .env("LOVELETTER_ROWS", &rows)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // A tree of its own, so that `stop` reaches everything that it starts.
    let mut running =
        tree::spawn(&mut command).map_err(|e| format!("the reader could not be started: {e}"))?;
    let child = running.child();
    if let Some(mut stdin) = child.stdin.take() {
        // A reader that does not read its input closes the pipe; that is
        // not a failure.
        let _ = write!(
            stdin,
            "{brief}\n\nThe sheet: {sheet}\nIt holds rows {} to {}.\n",
            job.first_row, job.last_row
        );
    }
    let stdout = collect(child.stdout.take());
    let stderr = collect(child.stderr.take());
    let started = Instant::now();
    let status = loop {
        match running.child().try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if stopping() => {
                running.stop();
                return Err("the run stopped before the reader answered".to_owned());
            }
            Ok(None) if started.elapsed() >= timeout => {
                running.stop();
                let seconds = timeout.as_secs_f64().round();
                return Err(format!(
                    "the reader gave no answer within {seconds} {}, so it was stopped",
                    if seconds == 1.0 { "second" } else { "seconds" }
                ));
            }
            Ok(None) => std::thread::sleep(POLL),
            Err(e) => {
                running.stop();
                return Err(format!("the reader could not be watched: {e}"));
            }
        }
    };
    let out = taken(&stdout);
    if !status.success() {
        let ended = match status.code() {
            Some(code) => format!("the reader failed with exit code {code}"),
            None => "the reader was stopped by a signal".to_owned(),
        };
        let said = taken(&stderr);
        let said = said.trim();
        return Err(if said.is_empty() {
            ended
        } else {
            format!("{ended}: {}", quoted(said))
        });
    }
    Ok(out)
}

/// What a reader prints, read on its own thread so that a full pipe never
/// stops the reader, and so that the run never waits on a pipe that a
/// process the reader left behind still holds.
type Collected = Arc<(Mutex<Vec<u8>>, Mutex<bool>)>;

fn collect(pipe: Option<impl Read + Send + 'static>) -> Collected {
    let collected: Collected = Arc::new((Mutex::new(Vec::new()), Mutex::new(false)));
    if let Some(mut pipe) = pipe {
        let into = Arc::clone(&collected);
        std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            loop {
                match pipe.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => held(&into.0).extend_from_slice(&buffer[..n]),
                }
            }
            *held(&into.1) = true;
        });
    } else {
        *held(&collected.1) = true;
    }
    collected
}

/// What was collected once the pipe closed, waiting a moment for the last
/// bytes. A pipe that a process left behind keeps open gives what came.
fn taken(collected: &Collected) -> String {
    let waited = Instant::now();
    while !*held(&collected.1) && waited.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(POLL);
    }
    String::from_utf8_lossy(&held(&collected.0)).into_owned()
}
