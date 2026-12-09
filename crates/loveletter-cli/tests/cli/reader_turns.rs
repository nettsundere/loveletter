//! CLI blackbox tests: only one reader reads at a time on the machine.
//!
//! Apple Vision keeps its compiled text model per executable name. So every
//! `loveletter-ocr` shares one model and one compile. Before it reads, the
//! reader takes the machine's single reading turn. The turn is a lock on
//! `/tmp/loveletter-ocr.lock` (`LOVELETTER_OCR_LOCK` names another file).
//! While another reader holds the turn, the reader reports that it is
//! waiting. `--warm` prepares the model once.
//!
//! The tests cover three sides:
//! - the measure's side (a waiting reader does not count against the time
//!   limit), with a stand-in reader;
//! - the reader's own turn, with the real `loveletter-ocr` on a picture
//!   that does not exist, so no recogniser is needed;
//! - one real reading on macOS, which runs two measures at once and checks
//!   that both finish.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::Value;

#[cfg(unix)]
use crate::legibility::printed_font;

#[cfg(unix)]
fn loveletter() -> assert_cmd::Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = assert_cmd::Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

/// Run `font legibility` with the reader at `ocr`, which gets `timeout`
/// seconds per picture.
#[cfg(unix)]
fn legibility_read_by(font: &Path, ocr: &Path, timeout: &str) -> Value {
    let out = loveletter()
        .env("LOVELETTER_OCR", ocr)
        .env("LOVELETTER_OCR_TIMEOUT", timeout)
        .arg("--font")
        .arg(font)
        .args(["font", "legibility", "--words", "mummy"])
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

/// A stand-in reader that accepts `--warm`. Before it reads, it sleeps for
/// `seconds`. When `says` is true, it first states that it is waiting for
/// another reading, and then that its turn came, as `loveletter-ocr` does
/// while another reader holds the turn. Without the states, its words alone
/// do not stop the clock.
#[cfg(unix)]
fn slow_reader(dir: &Path, name: &str, says: bool, seconds: u32) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let (waiting, turn) = if says {
        (
            r#"echo 'waiting for another reading to finish' >&2; echo '{"state":"waiting"}' >&2"#,
            r#"echo 'reading now' >&2; echo '{"state":"reading"}' >&2"#,
        )
    } else {
        (
            "echo 'waiting for another reading to finish' >&2",
            "echo 'another reading finished; reading now' >&2",
        )
    };
    let script = dir.join(name);
    std::fs::write(
        &script,
        format!(
            r#"#!/bin/sh
case " $* " in *" --warm "*) echo '{{"ready":true,"seconds":0}}'; exit 0 ;; esac
{waiting}
sleep {seconds}
{turn}
for picture in "$@"; do
  case "$picture" in *.png) ;; *) continue ;; esac
  printf '{{"width":100,"height":20,"lines":[{{"text":"minimum","box":[0,0,100,20]}}]}}\n'
done
"#
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// The time that a reader spends waiting for its turn does not count
/// against the time limit. With one second per picture, a reader that waits
/// four seconds and states the wait is read to the end. The same four
/// seconds with the same words but no stated wait count as a reader that
/// did not answer.
#[cfg(unix)]
#[test]
fn a_reader_waiting_for_its_turn_is_not_on_the_clock() {
    let (dir, ds) = printed_font();
    let waits = slow_reader(dir.path(), "waiting-reader.sh", true, 4);
    let v = legibility_read_by(&ds, &waits, "1");
    assert_eq!(v["ok"], true, "{v}");
    assert!(v["result"]["words_tested"].as_u64().unwrap() > 0, "{v}");

    let silent = slow_reader(dir.path(), "silent-reader.sh", false, 4);
    let v = legibility_read_by(&ds, &silent, "1");
    assert_eq!(v["ok"], false, "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("did not answer within 1 s"),
        "{v}"
    );
}

/// A stand-in reader whose recogniser prepares its text model for
/// `warm` seconds on `--warm`, and for `read` seconds before it reads. With
/// `states`, it states each second of the preparation, as `loveletter-ocr`
/// does with each step that Apple Vision takes; without, it is silent.
#[cfg(unix)]
fn preparing_reader(dir: &Path, name: &str, states: bool, warm: u32, read: u32) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let (step, done) = if states {
        (
            r#"echo '{"state":"preparing"}' >&2"#,
            r#"echo '{"state":"reading"}' >&2"#,
        )
    } else {
        (":", ":")
    };
    let script = dir.join(name);
    std::fs::write(
        &script,
        format!(
            r#"#!/bin/sh
prepare() {{ i=0; while [ $i -lt $1 ]; do {step}; sleep 1; i=$((i+1)); done; {done}; }}
case " $* " in
  *" --can-read "*) exit 1 ;;
  *" --warm "*) prepare {warm}; echo '{{"ready":true,"seconds":{warm}}}'; exit 0 ;;
esac
prepare {read}
for picture in "$@"; do
  case "$picture" in *.png) ;; *) continue ;; esac
  printf '{{"width":100,"height":20,"lines":[{{"text":"minimum","box":[0,0,100,20]}}]}}\n'
done
"#
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// A reader whose recogniser prepares its text model is given time from its
/// last step of the preparation, not from its start. With one second per
/// picture, the warm-up gets five seconds from each step, and so does a
/// later reading while it prepares. So a reader that states a step each
/// second is read to the end after seven seconds of warm-up and three of
/// preparation. The same waits without the steps count as a reader that
/// did not answer, at the warm-up and at the reading. While it waits, the
/// CLI says on stderr what the reader does.
#[cfg(unix)]
#[test]
fn a_reader_is_timed_from_its_last_step_of_preparation() {
    let (dir, ds) = printed_font();
    let run = |reader: &Path| {
        let out = loveletter()
            .env("LOVELETTER_OCR", reader)
            .env("LOVELETTER_OCR_TIMEOUT", "1")
            .arg("--font")
            .arg(&ds)
            .args(["font", "legibility", "--words", "mummy"])
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
        (v, String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (v, progress) = run(&preparing_reader(dir.path(), "steps.sh", true, 7, 3));
    assert_eq!(v["ok"], true, "{v}");
    assert!(progress.contains("text recogniser: 0 of "), "{progress}");
    assert!(progress.contains("getting ready"), "{progress}");
    assert!(progress.contains("preparing its text model"), "{progress}");
    assert!(
        progress
            .lines()
            .any(|l| l.starts_with("text recogniser: ") && l.ends_with("\u{2014} done")),
        "{progress}"
    );

    let (v, _) = run(&preparing_reader(dir.path(), "silent-warm.sh", false, 7, 0));
    assert_eq!(v["ok"], false, "{v}");
    let message = v["error"]["message"].as_str().unwrap();
    assert!(message.contains("its first reading"), "{v}");

    let (v, _) = run(&preparing_reader(dir.path(), "silent-read.sh", false, 0, 3));
    assert_eq!(v["ok"], false, "{v}");
    let message = v["error"]["message"].as_str().unwrap();
    assert!(message.contains("did not answer within 1 s"), "{v}");
}

/// A binary of this build. The programs are in `target/<profile>`, and the
/// test runs from a folder below it: `deps` up to cargo 1.99,
/// `build/<package>/<hash>/out` since cargo 1.100. The search goes up from
/// the test to the first folder that holds the program; when none does, the
/// answer is the place of the older layout, which the caller then finds
/// empty.
fn built(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    exe.ancestors()
        .skip(1)
        .map(|folder| folder.join(&file))
        .find(|candidate| candidate.is_file())
        .or_else(|| Some(exe.parent()?.parent()?.join(&file)))
}

/// The real reader, beside the CLI (`cargo test --workspace` builds it).
/// `None`, with a printed note, when this build has none or when the one it
/// has is older than the reader's own sources: an old reader has no turn, no
/// progress lines and no reason codes, so a test would wait for words that it
/// cannot say and fail with a bare timeout.
fn real_reader() -> Option<PathBuf> {
    let reader = built("loveletter-ocr")?;
    if !reader.is_file() {
        eprintln!("skipped: no loveletter-ocr beside the CLI; `cargo test --workspace` builds it");
        return None;
    }
    if let Some(newest) = newest_source()?
        && modified(&newest) > modified(&reader)
    {
        eprintln!(
            "skipped: the loveletter-ocr beside the CLI is older than {}; rebuild it with \
             `cargo build -p loveletter-ocr`, or run `cargo test --workspace`",
            newest.display()
        );
        return None;
    }
    Some(reader)
}

/// The reader sources of this tree: the crate's `src` folder, found from the
/// CLI's, and its newest file.
fn newest_source() -> Option<Option<PathBuf>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/loveletter-ocr/src");
    let mut newest: Option<(PathBuf, std::time::SystemTime)> = None;
    let mut queue = vec![root];
    while let Some(dir) = queue.pop() {
        let entries = std::fs::read_dir(&dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                queue.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let time = modified(&path);
            if newest.as_ref().is_none_or(|(_, t)| time > *t) {
                newest = Some((path, time));
            }
        }
    }
    Some(newest.map(|(path, _)| path))
}

/// When `path` was last written; the epoch when its time cannot be read.
fn modified(path: &Path) -> std::time::SystemTime {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
}

/// The reader's stderr, one line at a time, as the reader prints it.
fn stderr_lines(child: &mut Child) -> mpsc::Receiver<String> {
    let (tell, heard) = mpsc::channel();
    let err = child.stderr.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(err).lines() {
            let Ok(line) = line else { break };
            if tell.send(line).is_err() {
                break;
            }
        }
    });
    heard
}

/// Hold the lock on the turn file, as another reader would.
fn hold(path: &Path) -> std::fs::File {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .or_else(|_| std::fs::File::open(path))
        .unwrap();
    file.lock().unwrap();
    file
}

/// The reader waits for the machine's reading turn and states that it
/// waits. While the turn file is held, it says that it is waiting, states
/// `{"state":"waiting"}` and reads nothing. Once the file is released, it
/// states `{"state":"reading"}` and goes on. Here it goes on to a picture
/// that does not exist. It reports that at once, so no recogniser is needed.
#[test]
fn the_reader_waits_for_the_machines_one_turn() {
    let Some(reader) = real_reader() else { return };
    let dir = tempfile::tempdir().unwrap();
    let turn = dir.path().join("reader.lock");
    let held = hold(&turn);
    let mut child = Command::new(&reader)
        .arg(dir.path().join("not-there.png"))
        .env("LOVELETTER_OCR_LOCK", &turn)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let said = stderr_lines(&mut child);
    let first = said.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(
        first.starts_with("waiting for another reading to finish"),
        "{first}"
    );
    let stated = said.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(stated, r#"{"state":"waiting"}"#);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(child.try_wait().unwrap().is_none(), "it read while waiting");
    drop(held);
    let status = child.wait().unwrap();
    let rest: Vec<String> = said.iter().collect();
    assert!(
        rest.iter().any(|l| l == r#"{"state":"reading"}"#),
        "{rest:?}"
    );
    // The failure comes from the missing picture, not from a reader that
    // did not answer.
    assert_eq!(status.code(), Some(1), "{rest:?}");
}

/// `loveletter-ocr --warm` takes the machine's turn like a reading does.
/// It waits while the machine's own turn file is held, so it prepares the
/// recogniser after any other reader. It then prepares the recogniser and
/// reports that it is ready.
///
/// The test never ends the reader while it prepares. A reader that is ended
/// in the middle of a compile makes the next one start over. So where the
/// recogniser cannot read now, the test prints a note and stops.
#[test]
fn warming_takes_the_turn_and_says_it_is_ready() {
    let Some(reader) = real_reader() else { return };
    #[cfg(target_os = "macos")]
    let _one = crate::legibility::VISION
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // The machine's own turn file, where the reader looks for it: in `/tmp`
    // on Unix, in the person's temporary folder on Windows.
    let shared = if cfg!(windows) {
        std::env::temp_dir().join("loveletter-ocr.lock")
    } else {
        PathBuf::from("/tmp/loveletter-ocr.lock")
    };
    let turn = std::env::var_os("LOVELETTER_OCR_LOCK")
        .filter(|p| !p.is_empty())
        .map_or(shared, PathBuf::from);
    let held = hold(&turn);
    let mut child = Command::new(&reader)
        .arg("--warm")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let said = stderr_lines(&mut child);
    let first = said.recv_timeout(Duration::from_secs(30));
    std::thread::sleep(Duration::from_secs(2));
    let still_waiting = child.try_wait().unwrap().is_none();
    drop(held);
    let out = child.wait_with_output().unwrap();
    let rest: Vec<String> = said.iter().collect();
    let first = first.unwrap_or_default();
    assert!(
        first.starts_with("waiting for another reading to finish"),
        "{first} {rest:?}"
    );
    assert!(still_waiting, "it prepared while the turn was held");
    if !out.status.success() {
        eprintln!(
            "skipped: the platform's text recogniser cannot prepare now: {}",
            rest.join(" ")
        );
        return;
    }
    let reply: Value = serde_json::from_slice(&out.stdout).expect("one JSON line");
    assert_eq!(reply["ready"], true, "{reply}");
    assert!(reply["seconds"].as_f64().unwrap() >= 0.0, "{reply}");
}

/// Two measures that run at once on one Mac both finish, with the same
/// reading. Their readers take turns on the machine. They do not compile
/// Apple Vision's model side by side, or end each other's compile. The
/// test is skipped with a message where Vision cannot read now.
#[cfg(target_os = "macos")]
#[test]
fn two_measures_at_once_both_finish() {
    let _one = crate::legibility::VISION
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // Each measure gets its own copy, because a measure holds its font
    // while it reads.
    let fonts = [printed_font(), printed_font()];
    let config = tempfile::tempdir().unwrap();
    let cli = built("loveletter").unwrap();
    let runs: Vec<Child> = fonts
        .iter()
        .map(|(_, ds)| {
            Command::new(&cli)
                .env("LOVELETTER_CONFIG_DIR", config.path())
                .arg("--font")
                .arg(ds)
                .args(["font", "legibility", "--words", "mummy"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    let replies: Vec<Value> = runs
        .into_iter()
        .map(|run| {
            let out = run.wait_with_output().unwrap();
            serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
        })
        .collect();
    if replies.iter().any(crate::legibility::reader_away) {
        return;
    }
    for v in &replies {
        assert_eq!(v["ok"], true, "{v}");
    }
    assert_eq!(
        replies[0]["result"]["score"], replies[1]["result"]["score"],
        "{replies:?}"
    );
}
