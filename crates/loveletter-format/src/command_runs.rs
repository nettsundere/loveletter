//! What the command sheet (Font › More Commands…) reads from the
//! `loveletter` command: the commands and their arguments that `schema`
//! lists, and the reply of any command run on the open font. The apps run
//! the command, as an agent does, and show what it replies.

use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use loveletter_font::{Error, ErrorCode, FontStore, Result};

use crate::UfoStore;
use crate::family::{SessionPlace, cli};

/// How often a run checks whether its command ended or was stopped.
const POLL: Duration = Duration::from_millis(50);

/// How a command run through the `loveletter` command ended.
#[derive(Debug, Clone, PartialEq)]
pub enum CommandRun {
    /// The command replied: its whole envelope, `ok` with `result` or
    /// `error`.
    Replied(serde_json::Value),
    /// Cancel stopped it, and the font is as it was.
    Stopped,
}

/// The reply of `loveletter schema`, and the binary that gave it: its
/// path, its size and the time it was written.
type Stamp = (PathBuf, u64, Option<SystemTime>);

static SCHEMA: Mutex<Option<(Stamp, Arc<serde_json::Value>)>> = Mutex::new(None);

/// The reply (`result`) of `loveletter schema` from the `loveletter` command
/// beside the app. The schema of a build never changes, so the command runs
/// once for each build of the binary: the reply is kept, and reused while
/// the binary has the same path, size and time.
pub fn command_schema() -> Result<Arc<serde_json::Value>> {
    let cli = cli().ok_or_else(not_found)?;
    let meta = std::fs::metadata(&cli).map_err(|e| failed(&e))?;
    let stamp: Stamp = (cli.clone(), meta.len(), meta.modified().ok());
    if let Ok(kept) = SCHEMA.lock()
        && let Some((kept_stamp, schema)) = kept.as_ref()
        && *kept_stamp == stamp
    {
        return Ok(schema.clone());
    }
    let output =
        loveletter_process::window::without_a_window(&mut std::process::Command::new(&cli))
            .arg("schema")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|e| failed(&e))?;
    let reply: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|e| {
        Error::new(
            ErrorCode::Internal,
            format!("the loveletter command gave no JSON reply: {e}"),
        )
    })?;
    let schema = Arc::new(reply["result"].clone());
    if let Ok(mut kept) = SCHEMA.lock() {
        *kept = Some((stamp, schema.clone()));
    }
    Ok(schema)
}

impl SessionPlace {
    /// The command sheet's Run (and Preview, with `dry_run`): run the
    /// command named by `args` on this font, in this style, as this
    /// session's actor, as an agent does. The command saves the font
    /// itself, as one change in the history. `progress` gets each line that
    /// the command reports while it works.
    ///
    /// When `stop` is raised, the command is stopped, but only while the
    /// font's edit hold is free. A command that saves holds it for the
    /// save, so a save is never torn. A command that is already saving
    /// finishes, and its reply comes back as if Cancel was not pressed.
    pub fn run_command(
        &self,
        args: &[String],
        dry_run: bool,
        stop: &AtomicBool,
        progress: impl Fn(String) + Send + 'static,
    ) -> Result<CommandRun> {
        let mut command = self.cli_command(true)?;
        if dry_run {
            command.arg("--dry-run");
        }
        let mut child = command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| failed(&e))?;
        // The reply comes at the end, as one JSON document, and the progress
        // lines come on the error stream as the command works. Each is read on
        // its own thread, so that neither pipe fills and stalls the command.
        let mut stdout = child.stdout.take();
        let replying = std::thread::spawn(move || {
            let mut out = Vec::new();
            if let Some(pipe) = stdout.as_mut() {
                let _ = pipe.read_to_end(&mut out);
            }
            out
        });
        if let Some(stderr) = child.stderr.take() {
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(|l| l.ok()) {
                    progress(line);
                }
            });
        }
        // Where the font's edit hold is, found once Cancel is pressed.
        let mut root: Option<Option<PathBuf>> = None;
        let stopped = loop {
            if child.try_wait().map_err(|e| failed(&e))?.is_some() {
                break false;
            }
            if stop.load(Ordering::Relaxed)
                && let Some(root) = root.get_or_insert_with(|| {
                    UfoStore::open_style(self.path(), self.style())
                        .ok()
                        .map(|store| store.root().to_path_buf())
                })
                && let Some(_hold) = loveletter_font::hold_against_edits(root)
            {
                // Under the hold the command is not saving, so stopping it
                // tears nothing. It may have ended between the check above
                // and the hold; then its reply is whole, and is read below.
                if child.try_wait().ok().flatten().is_none() {
                    let _ = child.kill();
                }
                let _ = child.wait();
                break true;
            }
            std::thread::sleep(POLL);
        };
        let out = replying.join().unwrap_or_default();
        match serde_json::from_slice::<serde_json::Value>(&out) {
            Ok(reply) => Ok(CommandRun::Replied(reply)),
            // Stopped before it replied: it did nothing.
            Err(_) if stopped => Ok(CommandRun::Stopped),
            Err(e) => Err(Error::new(
                ErrorCode::Internal,
                format!("the loveletter command gave no JSON reply: {e}"),
            )),
        }
    }
}

fn not_found() -> Error {
    Error::new(
        ErrorCode::NotFound,
        "the loveletter command was not found beside the app",
    )
    .with_hint(
        "Install the loveletter command next to the app, put it on the PATH, or name it in LOVELETTER_CLI.",
    )
}

fn failed(e: &std::io::Error) -> Error {
    Error::new(
        ErrorCode::Internal,
        format!("could not run the loveletter command: {e}"),
    )
}
