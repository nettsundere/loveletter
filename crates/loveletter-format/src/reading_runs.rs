//! What the Blind Reading sheet reads from the `loveletter` command: the
//! change that `font reading sheets --change` read, the reads that `font
//! reading score` scored together, and a run of `font reading read`. The
//! apps run the command, as an agent does, and show what it replies.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use loveletter_font::{Error, ErrorCode, Result};

use crate::family::{ReadingScoreRun, SessionPlace, cli};

/// What `font reading sheets --change` picked, as the command replies it.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingChangeRun {
    /// How many glyphs the changes wrote.
    pub glyphs_written: usize,
    /// The characters that the changes wrote.
    pub characters_written: String,
    /// How many characters are built on what the changes wrote.
    pub users: usize,
    /// The users set on the sheets, the most common first.
    pub users_read: String,
}

/// Several reads of the same characters, scored together.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingReadsRun {
    pub font: Vec<ReadingSetReadRun>,
    pub reference: Vec<ReadingSetReadRun>,
    /// Misread in every read of the font and read right in the reference.
    pub confirmed: Vec<ReadingFaultRun>,
    /// Faults that only one read has.
    pub read_once: Vec<ReadingFaultRun>,
    /// Read right in one read of the font and wrong in another.
    pub noise: Vec<ReadingFlipRun>,
    pub font_agreement: ReadingAgreementRun,
}

/// One read of one set.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingSetReadRun {
    pub folder: String,
    pub answered: usize,
    pub read_right: usize,
}

/// A character misread in every read of the font.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingFaultRun {
    pub char: String,
    pub read_as: Vec<Option<String>>,
    pub same_each_time: bool,
}

/// A character that the reads of the font disagree on.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingFlipRun {
    pub char: String,
}

/// How often the reads of the font disagree.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingAgreementRun {
    pub read_again: usize,
    pub flipped: usize,
}

/// What `font reading read` did, as the command replies it.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingReadRun {
    /// How many sheets the folder holds.
    pub sheets: usize,
    pub read: Vec<ReadingSheetReadRun>,
    /// Sheets that an earlier run read.
    pub already_read: usize,
    pub failed: Vec<ReadingSheetFailedRun>,
    /// The score of every answer saved in the folder.
    pub score: Option<ReadingScoreRun>,
}

/// A sheet that the reader read.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingSheetReadRun {
    pub sheet: String,
}

/// A sheet that the reader could not read, and why.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingSheetFailedRun {
    pub sheet: String,
    pub why: String,
}

/// How often the run looks whether the command has finished or was stopped.
const POLL: Duration = Duration::from_millis(100);
/// How long the command may take to stop its readers and end, once asked.
const STOP_PATIENCE: Duration = Duration::from_secs(3);

impl SessionPlace {
    /// The Blind Reading sheet's Read Sheets: run `font reading read` on
    /// the folder `dir` with `reader`, through the `loveletter` command, as
    /// an agent does. The command reads the key and the sheets, not the
    /// font, and saves the answers beside the sheets as they come. Setting
    /// `stop` ends the command and its readers; the answers saved so far
    /// stay, and a later run reads only the sheets that have none. Returns
    /// `None` when stopped.
    ///
    /// With `--stop-when-input-closes`, the command stops its readers when
    /// its input closes. So the app holds the input open while the read runs
    /// and closes it to stop the read. If the app quits or crashes instead,
    /// the input closes with it, and the readers stop as well.
    pub fn reading_read(
        &self,
        dir: &Path,
        reader: &str,
        stop: &AtomicBool,
    ) -> Result<Option<ReadingReadRun>> {
        let Some(cli) = cli() else {
            return Err(Error::new(
                ErrorCode::NotFound,
                "the loveletter command was not found beside the app",
            )
            .with_hint(
                "Install the loveletter command next to the app, put it on the PATH, or name it in LOVELETTER_CLI.",
            ));
        };
        let failed = |e: std::io::Error| {
            Error::new(
                ErrorCode::Internal,
                format!("could not run the loveletter command: {e}"),
            )
        };
        let mut child = loveletter_process::window::without_a_window(&mut Command::new(cli))
            .args([
                "font",
                "reading",
                "read",
                "--stop-when-input-closes",
                "--reader",
                reader,
                "--",
            ])
            .arg(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(failed)?;
        let input = child.stdin.take();
        // The reply comes at the end, as one JSON document; read it on its
        // own thread so that the pipe never fills.
        let mut stdout = child.stdout.take();
        let reading = std::thread::spawn(move || {
            let mut out = Vec::new();
            if let Some(pipe) = stdout.as_mut() {
                let _ = pipe.read_to_end(&mut out);
            }
            out
        });
        loop {
            if stop.load(Ordering::Relaxed) {
                drop(input);
                end(&mut child);
                return Ok(None);
            }
            if child.try_wait().map_err(failed)?.is_some() {
                break;
            }
            std::thread::sleep(POLL);
        }
        let out = reading.join().unwrap_or_default();
        let reply: serde_json::Value = serde_json::from_slice(&out).map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("the loveletter command gave no JSON reply: {e}"),
            )
        })?;
        if reply["ok"] != serde_json::Value::Bool(true) {
            let message = reply["error"]["message"]
                .as_str()
                .unwrap_or("the loveletter command failed")
                .to_owned();
            let mut error = Error::new(ErrorCode::Internal, message);
            if let Some(hint) = reply["error"]["hint"].as_str() {
                error = error.with_hint(hint);
            }
            return Err(error);
        }
        serde_json::from_value(reply["result"].clone())
            .map(Some)
            .map_err(|e| {
                Error::new(
                    ErrorCode::Internal,
                    format!("the reply of font reading read could not be read: {e}"),
                )
            })
    }
}

/// End a command whose input was just closed. It stops its readers and
/// exits by itself. One that has not ended after [`STOP_PATIENCE`] is asked
/// to stop with SIGTERM, which stops its readers too, and is then killed.
/// Windows has no such request, so there the command is killed after that
/// wait. Its readers end with it: each runs in a job that the command holds
/// open, and Windows ends a job when its last handle closes.
fn end(child: &mut Child) {
    let ended = |child: &mut Child| {
        let waited = Instant::now();
        while waited.elapsed() < STOP_PATIENCE {
            if !matches!(child.try_wait(), Ok(None)) {
                return true;
            }
            std::thread::sleep(POLL);
        }
        false
    };
    if ended(child) {
        return;
    }
    if !loveletter_process::stop_request::ask(child) || !ended(child) {
        let _ = child.kill();
    }
    let _ = child.wait();
}
