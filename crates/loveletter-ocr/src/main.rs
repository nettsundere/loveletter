//! Read the letters in pictures. `font import-glyphs` then knows which letter
//! each shape is without being told, and `font legibility` learns how a
//! reader sees the font.
//!
//!     loveletter-ocr <image>... [--languages ru-RU,en-US] [--timeout 120]
//!     loveletter-ocr --warm [--languages ru-RU,en-US]
//!
//! The program writes one JSON document per picture to stdout, one per line,
//! in the order in which the pictures were given. It writes each document as
//! soon as the picture is read. A document holds the pixel size of the
//! picture and every line of text found in it, as its string and its box.
//! The boxes are in image pixels with the origin at the top left, the space
//! that the tracing code works in. One picture gives one line, which is one
//! JSON document. Many pictures in one run load the recogniser once.
//!
//! Each platform reads with its own recogniser, just as each has its own
//! window toolkit: Apple Vision on macOS, Tesseract on Linux and
//! Windows.Media.Ocr on Windows. The command, the reply, and everything
//! that `font import-glyphs` does with the reply are the same on all three.
//!
//! Apple Vision does not read while the Mac's screen is locked. So when the
//! program finds the screen locked, it does not start the reading. It says
//! so and exits with status 3 at once, instead of making every caller wait
//! for the watchdog. A recogniser that stops responding (the screen locked
//! during a run, a busy Mac) does not hold the caller forever either. The
//! watchdog ends the run with a plain reason when no picture has been read
//! for `--timeout` seconds (`LOVELETTER_OCR_TIMEOUT`, else 120), and exits
//! with status 3. Apple Vision prepares its text model once for each new
//! build of the reader, which takes minutes on a busy Mac, and a reader that
//! is ended before that finishes makes the next one start over. So a reading
//! that waits on the preparation gets five times the limit, and so does the
//! first reading of a run. The watchdog sees the preparation in Vision's
//! model cache (`model_cache`), and each of its steps starts the clock again.
//!
//! Beside its words for people, the reader states what it does for the
//! program that runs it, as one JSON object per line on stderr:
//!
//! - `{"state":"waiting"}`: another reader holds the machine's turn;
//! - `{"state":"reading"}`: the turn came, or the preparation below ended;
//! - `{"state":"preparing"}`: Apple Vision took a step in preparing its
//!   text model for this reader, so the reader is not stuck (see
//!   `model_cache`). The watchdog gives the reading five times its limit
//!   from the last such step, and the program that runs the reader should
//!   too;
//! - `{"state":"stopped","reason":"…"}`: the reader gave up, and exits with
//!   status 3. The reason is `locked` (the screen is locked), `preparing`
//!   (Apple Vision is compiling its text model for this reader), `compiler_runs`
//!   (Apple's model compiler runs, for whom the reader cannot tell), `busy`
//!   (nothing else holds the reading up) or `unknown` (a check gave no answer).
//!
//! The program concludes from these lines and never from the words, so
//! rewording a message changes no conclusion.
//!
//! Only one reader reads at a time on the machine. Apple Vision keeps its
//! compiled model per executable name and code-signing identifier, and
//! every build of the reader carries the same identifier (see `identity`).
//! So every `loveletter-ocr` (the CLI's measures, both apps, tests, other
//! people's runs) shares one model and one compile. Two readers that start cold would compile it twice, and one that
//! is ended during the compile would make the other start over. So each run
//! first takes a lock on `/tmp/loveletter-ocr.lock` (`LOVELETTER_OCR_LOCK`
//! names another file) and holds it until it exits. A run that finds the
//! lock taken prints "waiting for another reading to finish" on stderr,
//! waits, and prints "reading now" when its turn comes. The watchdog's clock
//! starts then.
//!
//!     loveletter-ocr --can-read el-GR,ru-RU
//!
//! `--can-read` names which of the given languages the recogniser reads, as
//! `{"can_read":["ru-RU"]}`. Apple Vision has no model for some languages
//! (Greek, for one). Asked to read them, it reads the picture in another
//! language and does not say so. The caller asks first and leaves out the
//! text that no reading could judge. Tesseract reads every language that it
//! has data for and names a missing package when it reads, so on Linux every
//! language is named. Windows names the languages whose recognisers the
//! person added. The question needs no picture, no turn and no model.
//!
//! `--warm` takes the same turn and prepares the recogniser without a
//! picture. Vision reads a word of its own, so the compile happens once,
//! with the time limit of a first reading, before anyone reads. It writes
//! `{"ready":true,"seconds":…}`. Tesseract has nothing to prepare, so there
//! `--warm` only checks that Tesseract runs. On Windows, `--warm` reads
//! Vision's word with the Windows recogniser, which checks the whole path.

use std::io::Write;
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
mod identity;
mod model_cache;
#[cfg(target_os = "macos")]
mod processes;
#[cfg(target_os = "linux")]
mod tesseract;
#[cfg(target_os = "macos")]
mod vision;
#[cfg(any(test, windows))]
mod windows_ocr;

/// What a recogniser found: the picture's size, and the lines of text in it.
#[derive(Debug, serde::Serialize)]
pub struct Reading {
    pub width: usize,
    pub height: usize,
    pub lines: Vec<Line>,
}

/// One line of text and the box that it was read in, in image pixels.
#[derive(Debug, serde::Serialize)]
pub struct Line {
    pub text: String,
    #[serde(rename = "box")]
    pub bounds: [f64; 4],
}

/// How long a reading may go without an answer when no other limit is given.
/// Once the recogniser is ready, it reads a picture in a fraction of a
/// second. Loading the recogniser from its cache takes seconds, not minutes,
/// even on a busy machine.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

/// A reading that waits on a compile of the text model, and the first
/// reading of a run, get this many times the usual time limit. Apple Vision
/// compiles its text model for this Mac's Neural Engine once for the
/// reader's identifier, which every build of it carries (its cache is
/// `~/Library/Caches/loveletter-ocr`; see `identity`). The compile takes
/// minutes on a busy Mac. A reader that is ended before the
/// compile finishes abandons it, and the next one starts over. So a short
/// watchdog during the compile would keep the model from ever being ready.
const WARM_UP_FACTOR: u32 = 5;

/// How long a reading may go without an answer while the screen is locked:
/// Apple Vision does not read then, so waiting the full time helps nobody.
#[cfg(target_os = "macos")]
const LOCKED_TIMEOUT: Duration = Duration::from_secs(10);

/// The exit status of a run that the watchdog ended, or of a run that did not
/// start because the recogniser cannot read now. A caller can then tell "the
/// reader is not answering" apart from "the reader could not read this
/// picture".
const NO_ANSWER: u8 = 3;

/// Why a reader gave up: the code that it states beside the words for
/// people (see the module's notes). Off the Mac only a busy machine holds a
/// reading up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
enum Reason {
    /// The Mac's screen is locked, and Apple Vision does not read then.
    Locked,
    /// Apple Vision is compiling its text model for this reader, so the model
    /// is surely not ready.
    Preparing,
    /// Apple's model compiler runs, but the reader cannot tell for whom, or
    /// whether it works.
    CompilerRuns,
    /// Nothing else holds the reading up, so the machine is too busy.
    Busy,
    /// A check gave no answer, so the reader does not know why.
    Unknown,
}

impl Reason {
    fn code(self) -> &'static str {
        match self {
            Reason::Locked => "locked",
            Reason::Preparing => "preparing",
            Reason::CompilerRuns => "compiler_runs",
            Reason::Busy => "busy",
            Reason::Unknown => "unknown",
        }
    }
}

/// State what the reader does, as one JSON line on stderr for the program
/// that runs it: `waiting`, `reading`, or `stopped` with its reason. The
/// words for people come on lines of their own.
fn tell(state: &str, reason: Option<Reason>) {
    match reason {
        Some(reason) => eprintln!(r#"{{"state":"{state}","reason":"{}"}}"#, reason.code()),
        None => eprintln!(r#"{{"state":"{state}"}}"#),
    }
}

/// Why nothing is read on a platform where loveletter knows no recogniser.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
const NO_RECOGNISER: &str = "loveletter-ocr knows no text recogniser on this platform: it reads \
                             on macOS, Linux and Windows.";

/// Why a reading is not started while this Mac's screen is locked.
#[cfg(target_os = "macos")]
pub(crate) const LOCKED: &str = "Apple Vision does not read while this Mac's screen is locked, so \
                                 nothing was read. Unlock the Mac and run again.";

fn main() -> ExitCode {
    // Before anything else: a reader with cargo's identifier signs its
    // file and starts over from it, so that Apple Vision keeps one model.
    #[cfg(target_os = "macos")]
    identity::take_fixed_identifier();
    let mut args = std::env::args().skip(1);
    let mut paths: Vec<String> = Vec::new();
    let mut languages: Option<String> = None;
    let mut timeout: Option<String> = std::env::var("LOVELETTER_OCR_TIMEOUT").ok();
    let mut warm = false;
    let mut asked: Option<String> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--languages" => languages = args.next(),
            "--timeout" => timeout = args.next(),
            "--warm" => warm = true,
            "--can-read" => asked = args.next(),
            _ => paths.push(arg),
        }
    }
    if let Some(asked) = asked {
        // A recogniser that cannot say what it reads gives no answer, so the
        // caller does not keep a guess as the answer.
        let Some(known) = can_read(&asked) else {
            eprintln!("the text recogniser did not say which languages it reads");
            return ExitCode::FAILURE;
        };
        let reply = serde_json::json!({ "can_read": known });
        let mut out = std::io::stdout().lock();
        return match writeln!(out, "{reply}").and_then(|()| out.flush()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    if paths.is_empty() != warm {
        eprintln!(
            "usage: loveletter-ocr <image>... [--languages ru-RU,en-US] [--timeout 120]\n       \
             loveletter-ocr --warm [--languages ru-RU,en-US]\n       \
             loveletter-ocr --can-read el-GR,ru-RU"
        );
        return ExitCode::from(2);
    }
    let timeout = match timeout.as_deref().map(str::parse::<f64>) {
        None => DEFAULT_TIMEOUT,
        Some(Ok(s)) if s.is_finite() && s > 0.0 => Duration::from_secs_f64(s),
        Some(_) => {
            eprintln!("--timeout takes a number of seconds above zero, such as 120");
            return ExitCode::from(2);
        }
    };

    // Held until the process exits, however it exits.
    let _turn = take_turn();
    let answered = watchdog(timeout);
    let mut out = std::io::stdout().lock();
    if warm {
        let started = Instant::now();
        return match prepare(languages.as_deref()) {
            Ok(()) => {
                let reply = serde_json::json!({
                    "ready": true,
                    "seconds": (started.elapsed().as_secs_f64() * 100.0).round() / 100.0,
                });
                if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
                    return ExitCode::FAILURE;
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                failed(&e)
            }
        };
    }
    for path in &paths {
        match read(path, languages.as_deref()) {
            Ok(reading) => {
                let written = serde_json::to_string(&reading)
                    .map_err(|e| e.to_string())
                    .and_then(|json| writeln!(out, "{json}").map_err(|e| e.to_string()))
                    .and_then(|()| out.flush().map_err(|e| e.to_string()));
                if let Err(e) = written {
                    eprintln!("cannot write the reading: {e}");
                    return ExitCode::FAILURE;
                }
            }
            Err(e) => {
                // The caller names the picture. Printing the reason alone keeps
                // the message the same from one temporary file to the next.
                eprintln!("{e}");
                return failed(&e);
            }
        }
        // A reading came back: the recogniser is alive, the clock restarts.
        let _ = answered.send(());
    }
    ExitCode::SUCCESS
}

/// The exit status for a reading that failed with `why`: [`NO_ANSWER`]
/// where the recogniser cannot read now (the screen is locked), and plain
/// failure where it could not read this picture.
fn failed(why: &str) -> ExitCode {
    #[cfg(target_os = "macos")]
    if why == LOCKED {
        tell("stopped", Some(Reason::Locked));
        return ExitCode::from(NO_ANSWER);
    }
    let _ = why;
    ExitCode::FAILURE
}

/// The languages of `asked` (comma separated BCP 47 tags) that this
/// recogniser reads, or `None` when it cannot say.
fn can_read(asked: &str) -> Option<Vec<String>> {
    let asked = asked
        .split(',')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned);
    #[cfg(target_os = "macos")]
    return vision::can_read(asked.collect());
    #[cfg(target_os = "linux")]
    return Some(asked.collect());
    #[cfg(windows)]
    return windows_ocr::can_read(asked.collect());
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        drop(asked);
        None
    }
}

fn read(path: &str, languages: Option<&str>) -> Result<Reading, String> {
    #[cfg(target_os = "macos")]
    return vision::read(path, languages);
    #[cfg(target_os = "linux")]
    return tesseract::read(path, languages);
    #[cfg(windows)]
    return windows_ocr::read(path, languages);
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (path, languages);
        Err(NO_RECOGNISER.to_owned())
    }
}

/// Prepare the recogniser so that the next reading is quick: on a Mac, Vision
/// compiles its text model the first time this executable reads.
fn prepare(languages: Option<&str>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return vision::warm(languages);
    #[cfg(target_os = "linux")]
    return tesseract::warm(languages);
    #[cfg(windows)]
    return windows_ocr::warm(languages);
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = languages;
        Err(NO_RECOGNISER.to_owned())
    }
}

/// The file whose lock grants the machine's single reading turn. It is in
/// `/tmp`, which every user of the machine shares (a Mac's `$TMPDIR` is per
/// user), unless `LOVELETTER_OCR_LOCK` names another file. Windows has no
/// `/tmp`, so there the file is in the person's own temporary folder.
fn turn_file() -> std::path::PathBuf {
    let shared = if cfg!(windows) {
        std::env::temp_dir().join("loveletter-ocr.lock")
    } else {
        "/tmp/loveletter-ocr.lock".into()
    };
    std::env::var_os("LOVELETTER_OCR_LOCK")
        .filter(|p| !p.is_empty())
        .map_or(shared, Into::into)
}

/// Take the machine's single reading turn. While another reader holds it,
/// wait and say so. The turn is the lock on [`turn_file`]. The system
/// releases the lock when this process exits, however it exits. Where the
/// file cannot be opened at all, the reading goes ahead without a turn, as it
/// did before turns existed.
fn take_turn() -> Option<std::fs::File> {
    let path = turn_file();
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .inspect(|_| {
            // Anyone on the machine may wait for the turn, whoever made the
            // file. Only the owner of the file can change its permissions, so
            // a refusal here is fine.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666));
            }
        })
        .or_else(|_| std::fs::File::open(&path))
        .ok()?;
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            eprintln!(
                "waiting for another reading to finish: one reader reads at a time on this \
                 machine, so the recogniser prepares its text model once"
            );
            tell("waiting", None);
            file.lock().ok()?;
            eprintln!("another reading finished; reading now");
            tell("reading", None);
            Some(file)
        }
        Err(std::fs::TryLockError::Error(_)) => None,
    }
}

/// Start the clock. A message on the returned sender means that a picture
/// was read. If no picture is read within `timeout` of the start or of the
/// last sign of progress, the run ends with the reason on stderr and status
/// [`NO_ANSWER`]. A picture read is a sign of progress, and so is each step
/// of a compile of Apple Vision's model for this reader: the reader is not
/// stuck while Vision prepares the model. The recogniser waits on the
/// system, not on this program, so ending the process is the only way to
/// stop it. Nothing that it holds outlives the process.
fn watchdog(timeout: Duration) -> mpsc::Sender<()> {
    let (answered, ticks) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        let mut since = Instant::now();
        let mut first = true;
        // The model cache as the last check saw this reader's compile.
        let mut compile = model_cache::own_compile();
        // Whether the words about the preparation were written already.
        let mut said = false;
        loop {
            match ticks.recv_timeout(Duration::from_secs(1)) {
                Ok(()) => {
                    since = Instant::now();
                    first = false;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            let seen = model_cache::own_compile();
            let compiling = seen.as_ref().map(model_cache::OwnCompile::under_way);
            // A step of a compile for this reader, or its end, is a sign of
            // progress. The program that runs the reader learns it from the
            // state line.
            if let Some(now) = &seen
                && let Some(step) = model_cache::step(compile.as_ref(), now)
            {
                since = Instant::now();
                match step {
                    model_cache::Step::Preparing => {
                        if !said {
                            eprintln!(
                                "Apple Vision is preparing its text model for this reader, which \
                                 it does once on this Mac; leave it to finish, which takes \
                                 minutes on a busy Mac"
                            );
                            said = true;
                        }
                        tell("preparing", None);
                    }
                    model_cache::Step::Ended => tell("reading", None),
                }
            }
            if seen.is_some() {
                compile = seen;
            }
            if let Some((reason, why)) = no_answer(since.elapsed(), timeout, first, compiling) {
                eprintln!("{why}");
                tell("stopped", Some(reason));
                std::process::exit(i32::from(NO_ANSWER));
            }
        }
    });
    answered
}

/// Why the program gives up on the reading after `waited` without a sign
/// of progress, as the reason's code and the words for people, or `None`
/// while it is still worth waiting. A reading that waits on a compile of
/// Apple Vision's model for this reader (`compiling`, `None` when the cache
/// could not be read) gets [`WARM_UP_FACTOR`] times the time limit. So does
/// the `first` reading of a run, which may start such a compile.
fn no_answer(
    waited: Duration,
    timeout: Duration,
    first: bool,
    compiling: Option<bool>,
) -> Option<(Reason, String)> {
    let allowed = if first || compiling == Some(true) {
        timeout * WARM_UP_FACTOR
    } else {
        timeout
    };
    #[cfg(target_os = "macos")]
    {
        let locked = if waited >= LOCKED_TIMEOUT.min(timeout) {
            screen_is_locked()
        } else {
            None
        };
        if locked == Some(true) {
            return Some((
                Reason::Locked,
                format!(
                    "Apple Vision did not answer within {} s: it does not read while this Mac's \
                     screen is locked. Unlock the Mac and run again.",
                    waited.as_secs()
                ),
            ));
        }
        if waited < allowed {
            return None;
        }
        let compiler = if compiling == Some(true) {
            None
        } else {
            neural_engine_compiler_runs()
        };
        let reason = reason(locked, compiling, compiler);
        let s = allowed.as_secs();
        let words = match reason {
            Reason::Preparing => format!(
                "Apple Vision is preparing its text model for this reader, and it was not done \
                 within {s} s. Vision does this once on this Mac, and on a busy Mac it takes \
                 minutes. A reading that is ended before the preparation is \
                 done makes the next one start it over. Run again when the Mac is free and \
                 leave it to finish, or give more time with --timeout (LOVELETTER_OCR_TIMEOUT; \
                 a reading that waits on the preparation gets {WARM_UP_FACTOR} times it)."
            ),
            // The kernel names the compiler, but it keeps the CPU time of a
            // process that runs as root from an ordinary user. So the
            // compiler may be at work or idle.
            Reason::CompilerRuns => format!(
                "Apple Vision did not answer within {s} s. Apple's model compiler is running. \
                 Vision may be compiling its text model again, as it does after a reading was \
                 cut short, or the Mac may be too busy. Leave it a few minutes to finish, then \
                 run again, or give more time with --timeout (LOVELETTER_OCR_TIMEOUT)."
            ),
            Reason::Busy => format!(
                "Apple Vision did not answer within {s} s. The Mac may be too busy; run again \
                 when it is free, or give more time with --timeout (LOVELETTER_OCR_TIMEOUT)."
            ),
            Reason::Locked | Reason::Unknown => format!(
                "Apple Vision did not answer within {s} s, and this Mac did not say why. Vision \
                 may be compiling its text model again, as it does after a reading was cut \
                 short, the Mac may be too busy, or its screen may be locked. Leave it a few \
                 minutes, then run again, or give more time with --timeout \
                 (LOVELETTER_OCR_TIMEOUT)."
            ),
        };
        Some((reason, words))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = compiling;
        let recogniser = if cfg!(target_os = "linux") {
            "Tesseract"
        } else if cfg!(windows) {
            "The Windows text recogniser"
        } else {
            "The text recogniser"
        };
        // Off the Mac, no screen lock and no model compile hold a reading
        // up, so only a busy machine does.
        (waited >= allowed).then(|| {
            (
                Reason::Busy,
                format!(
                    "{recogniser} did not answer within {} s. The machine may be too busy; run \
                     again when it is free, or give more time with --timeout \
                     (LOVELETTER_OCR_TIMEOUT).",
                    allowed.as_secs()
                ),
            )
        })
    }
}

/// Why a reading that ran out of time stopped, from what the checks found:
/// whether the screen is locked, whether Apple Vision compiles its model for
/// this reader, and whether Apple's model compiler runs. A check that gave
/// no answer is `None`. A wait that no check explains is put down to a busy
/// machine only when every check answered.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn reason(locked: Option<bool>, compiling: Option<bool>, compiler: Option<bool>) -> Reason {
    if locked == Some(true) {
        Reason::Locked
    } else if compiling == Some(true) {
        Reason::Preparing
    } else if compiler == Some(true) {
        Reason::CompilerRuns
    } else if locked == Some(false) && compiling == Some(false) && compiler == Some(false) {
        Reason::Busy
    } else {
        Reason::Unknown
    }
}

/// Whether Apple's Neural Engine model compiler runs, or `None` when the
/// kernel gave no clear answer. Vision's recogniser waits on the compiler.
/// It compiles the text model once per executable, and again after a reader
/// was ended before the compile finished. The kernel is asked a few times;
/// a check that still fails is unknown, never "not running".
#[cfg(target_os = "macos")]
fn neural_engine_compiler_runs() -> Option<bool> {
    (0..3).find_map(|attempt| {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(100));
        }
        processes::named("ANECompilerService").map(|found| !found.is_empty())
    })
}

/// Whether this Mac's screen is locked, or `None` when the Mac gave no
/// answer. The window server answers from inside this process, so the check
/// starts no program. `ioreg` is a program, and under heavy load it can fail
/// to start, which looked like an unlocked screen. A process outside the
/// login session (one started over SSH) gets no answer from the window
/// server, so the check then reads the same value from the kernel's registry,
/// which answers in every session. An unknown lock never stops a reading,
/// and the watchdog never reports it as locked.
#[cfg(target_os = "macos")]
pub(crate) fn screen_is_locked() -> Option<bool> {
    window_server_lock().or_else(registry_lock)
}

/// Whether the window server says that the screen is locked: it keeps the
/// answer in the session's own dictionary, and answers only inside the
/// login session.
#[cfg(target_os = "macos")]
fn window_server_lock() -> Option<bool> {
    use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
    let session = objc2_core_graphics::CGSessionCopyCurrentDictionary()?;
    // SAFETY: the window server describes the session with string keys, and
    // every value in a Core Foundation dictionary is a Core Foundation value.
    let session: CFRetained<CFDictionary<CFString, CFType>> =
        unsafe { CFRetained::cast_unchecked(session) };
    // The window server sets the key only while the screen is locked.
    let Some(locked) = session.get(&CFString::from_static_str("CGSSessionScreenIsLocked")) else {
        return Some(false);
    };
    if let Some(locked) = locked.downcast_ref::<CFBoolean>() {
        return Some(locked.as_bool());
    }
    locked
        .downcast_ref::<CFNumber>()
        .and_then(CFNumber::as_i64)
        .map(|n| n != 0)
}

/// Whether the kernel's registry says that the screen is locked: the same
/// property that `ioreg -n Root -d1` prints, read in this process. The
/// registry answers outside the login session, where the window server does
/// not.
#[cfg(target_os = "macos")]
fn registry_lock() -> Option<bool> {
    use objc2_core_foundation::{CFBoolean, CFRetained, CFString, CFType};

    // IOKit, the framework that owns the registry.
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IORegistryGetRootEntry(master_port: u32) -> u32;
        fn IORegistryEntryCreateCFProperty(
            entry: u32,
            key: *const CFString,
            allocator: *const std::ffi::c_void,
            options: u32,
        ) -> *const CFType;
        fn IOObjectRelease(object: u32) -> u32;
    }

    // The default main port.
    const MAIN_PORT_DEFAULT: u32 = 0;
    // SAFETY: the root entry of the registry is a plain query of the IOKit
    // framework, which needs no setup.
    let root = unsafe { IORegistryGetRootEntry(MAIN_PORT_DEFAULT) };
    if root == 0 {
        return None;
    }
    let key = CFString::from_static_str("IOConsoleLocked");
    // SAFETY: the root entry is valid until it is released below, the key
    // outlives the call, and a null allocator asks for the default one.
    let value = unsafe { IORegistryEntryCreateCFProperty(root, &*key, std::ptr::null(), 0) };
    // SAFETY: the entry was returned by the registry and is released once.
    unsafe { IOObjectRelease(root) };
    let value = std::ptr::NonNull::new(value as *mut CFType)?;
    // SAFETY: the property is a Core Foundation value that the registry
    // returned with a reference of its own, which `CFRetained` takes over.
    let value: CFRetained<CFType> = unsafe { CFRetained::from_raw(value) };
    // The property is set only while the screen is locked.
    value
        .downcast_ref::<CFBoolean>()
        .map(|locked| locked.as_bool())
}

// Why not the CLI or the UI: a test cannot lock the screen of the Mac that runs it. So this test
// compares the in-process answer with that of `ioreg`, the program that it replaced, in whatever
// state the screen is.
#[cfg(all(test, target_os = "macos"))]
mod lock_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_registry_and_ioreg_agree_on_the_lock() {
        let Some(locked) = registry_lock() else {
            eprintln!("skipped: the registry gave no answer");
            return;
        };
        let out = std::process::Command::new("ioreg")
            .args(["-n", "Root", "-d1"])
            .output()
            .unwrap();
        let by_ioreg = String::from_utf8_lossy(&out.stdout).contains("\"IOConsoleLocked\" = Yes");
        assert_eq!(locked, by_ioreg);
    }

    #[test]
    fn the_window_server_and_ioreg_agree_on_the_lock() {
        let Some(locked) = screen_is_locked() else {
            eprintln!(
                "skipped: this process runs outside the login session, so the window server \
                 does not say whether the screen is locked"
            );
            return;
        };
        let out = std::process::Command::new("ioreg")
            .args(["-n", "Root", "-d1"])
            .output()
            .unwrap();
        let by_ioreg = String::from_utf8_lossy(&out.stdout).contains("\"IOConsoleLocked\" = Yes");
        assert_eq!(locked, by_ioreg);
    }
}

// Why not the CLI or the UI: a test outside the binary cannot drive the watchdog's clock
// without waiting the minutes that it allows. The CLI e2e tests cover the message itself.
// On a Mac the screen and the model compiler also change the answer, so these run on Linux only.
#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_first_reading_gets_five_times_the_allowance() {
        let timeout = Duration::from_secs(120);
        assert!(no_answer(Duration::from_secs(300), timeout, true, None).is_none());
        assert!(no_answer(Duration::from_secs(600), timeout, true, None).is_some());
        assert!(no_answer(Duration::from_secs(100), timeout, false, None).is_none());
        let (reason, later) = no_answer(Duration::from_secs(120), timeout, false, None).unwrap();
        assert!(later.contains("120 s"), "{later}");
        assert_eq!(reason, Reason::Busy);
    }

    #[test]
    fn a_reading_that_waits_on_a_compile_gets_five_times_the_allowance() {
        let timeout = Duration::from_secs(120);
        assert!(no_answer(Duration::from_secs(300), timeout, false, Some(true)).is_none());
        assert!(no_answer(Duration::from_secs(600), timeout, false, Some(true)).is_some());
        assert!(no_answer(Duration::from_secs(300), timeout, false, Some(false)).is_some());
    }
}

// Why not the CLI or the UI: the CLI cannot lock the screen or start Apple's model compiler on
// demand, so it cannot reach most of these cases. The CLI e2e tests check that the CLI concludes
// from each code.
#[cfg(test)]
mod reason_tests {
    use super::*;

    #[test]
    fn each_finding_gives_its_reason() {
        let (yes, no) = (Some(true), Some(false));
        assert_eq!(reason(yes, None, None), Reason::Locked);
        assert_eq!(reason(no, yes, yes), Reason::Preparing);
        assert_eq!(reason(no, no, yes), Reason::CompilerRuns);
        assert_eq!(reason(None, None, yes), Reason::CompilerRuns);
        assert_eq!(reason(no, no, no), Reason::Busy);
    }

    #[test]
    fn a_check_without_an_answer_leaves_the_reason_unknown() {
        let no = Some(false);
        assert_eq!(reason(None, no, no), Reason::Unknown);
        assert_eq!(reason(no, None, no), Reason::Unknown);
        assert_eq!(reason(no, no, None), Reason::Unknown);
    }

    #[test]
    fn each_reason_has_its_own_code() {
        let all = [
            Reason::Locked,
            Reason::Preparing,
            Reason::CompilerRuns,
            Reason::Busy,
            Reason::Unknown,
        ];
        let codes: std::collections::BTreeSet<&str> = all.iter().map(|r| r.code()).collect();
        assert_eq!(codes.len(), all.len());
    }
}
