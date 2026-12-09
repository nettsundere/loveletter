//! CLI e2e: `font reading read` stops every reader that it started, the
//! reader's own children included, on SIGTERM, on Ctrl-C (SIGINT), and with
//! `--stop-when-input-closes` when its input closes. The apps pass that flag
//! and stop a read by closing the command's input, so a read cannot outlive
//! the window that started it. Without the flag, an input that closes stops
//! nothing, as tools that close a command's input at once expect. The
//! test's reader never answers: it writes the numbers of its processes to a
//! file and waits, so the test can check that each of them has ended.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin("loveletter"));
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd.env("LOVELETTER_INSTALLED_FONTS", config.path());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// Two sheets of a font's characters, in `dir/sheets`.
fn two_sheets(dir: &Path) -> PathBuf {
    let ds = crate::fixtures::font_into(
        &dir.join("font"),
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    let out = dir.join("sheets");
    let asked =
        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789àáâãäåèéêëìíîïòóôõöùúûü";
    let written = ok(
        &ds,
        &[
            "font",
            "reading",
            "sheets",
            asked,
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert_eq!(written["sets"][0]["sheets"].as_array().unwrap().len(), 2);
    out
}

/// A reader that never answers. It starts a child, which starts a sleep of
/// its own, and writes the numbers of the command, itself, the child and the
/// sleep to `$PIDS`.
const SLOW_READER: &str =
    r#"( sleep 47 & echo $! >> "$PIDS"; wait ) & echo "$PPID $$ $!" >> "$PIDS"; wait"#;

/// The process numbers in the file, once both readers wrote all of theirs.
fn started_readers(pids: &Path) -> Vec<u32> {
    let start = Instant::now();
    loop {
        let text = std::fs::read_to_string(pids).unwrap_or_default();
        let numbers: Vec<u32> = text
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect();
        // Two readers, four numbers each.
        if numbers.len() >= 8 {
            return numbers;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the readers did not start: {text:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Whether the process still runs, as the kernel reports it. When the
/// kernel gives no clear answer, the test asks again; it never counts such
/// a process as ended.
fn running(pid: u32) -> bool {
    let start = Instant::now();
    loop {
        if let Some(runs) = process_runs(pid) {
            return runs;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "the system did not say whether process {pid} runs"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Whether the process runs, or `None` when the kernel gave no clear
/// answer. A signal 0 (`kill(pid, 0)`) says whether a process has the
/// number. It starts no program, so it answers under any load, where `ps`
/// could fail to start and look like an empty list. A process that ended
/// and waits for its parent to reap it (a zombie) keeps its number but runs
/// no more. So a second question tells a zombie apart.
fn process_runs(pid: u32) -> Option<bool> {
    use rustix::io::Errno;
    let pid = rustix::process::Pid::from_raw(i32::try_from(pid).ok()?)?;
    match rustix::process::test_kill_process(pid) {
        Err(Errno::SRCH) => Some(false),
        // A process of another user refuses the signal, but it exists.
        Ok(()) | Err(Errno::PERM) => not_a_zombie(pid),
        Err(_) => None,
    }
}

/// Whether the process that has this number is not a zombie. Linux shows a
/// zombie's state as `Z` in `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
fn not_a_zombie(pid: rustix::process::Pid) -> Option<bool> {
    let stat = match std::fs::read_to_string(format!("/proc/{}/stat", pid.as_raw_nonzero())) {
        Ok(stat) => stat,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(false),
        Err(_) => return None,
    };
    // The state follows the program's name, which is in brackets and may
    // hold spaces and brackets of its own.
    let state = stat.rsplit_once(')')?.1.split_whitespace().next()?;
    Some(!matches!(state, "Z" | "X"))
}

/// Whether the process that has this number is not a zombie. macOS answers
/// `getpgid` for a running process only.
#[cfg(not(target_os = "linux"))]
fn not_a_zombie(pid: rustix::process::Pid) -> Option<bool> {
    match rustix::process::getpgid(Some(pid)) {
        Ok(_) => Some(true),
        Err(rustix::io::Errno::SRCH) => Some(false),
        Err(_) => None,
    }
}

fn exited(child: &mut Child) -> std::process::ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "the command did not end within 10 seconds of being stopped"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Sends the signal straight to the command. The test starts no `kill`
/// program, which could fail to start under heavy load.
fn signal(child: &Child, name: &str) {
    use rustix::process::{Pid, Signal, kill_process};
    let signal = match name {
        "-TERM" => Signal::TERM,
        "-INT" => Signal::INT,
        _ => panic!("the test sends no {name}"),
    };
    kill_process(Pid::from_child(child), signal).unwrap_or_else(|e| panic!("kill {name}: {e}"));
}

#[test]
fn a_read_stops_every_reader_it_started_when_it_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let sheets = two_sheets(dir.path());
    for how in ["the input closes", "-TERM", "-INT"] {
        let pids = dir.path().join(format!("pids{how}"));
        let mut cmd = loveletter();
        cmd.args(["font", "reading", "read", "--reader", SLOW_READER]);
        if how == "the input closes" {
            cmd.arg("--stop-when-input-closes");
        }
        cmd.arg("--")
            .arg(&sheets)
            .env("PIDS", &pids)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd.spawn().unwrap();
        let input = child.stdin.take();
        let started = started_readers(&pids);
        assert!(
            started.iter().all(|&pid| running(pid)),
            "{how}: {started:?}"
        );
        // Each reader writes its parent, itself and its child on one line.
        // The line of the child's own sleep can come first under load.
        let text = std::fs::read_to_string(&pids).unwrap();
        let parents: Vec<u32> = text
            .lines()
            .filter_map(|line| {
                let numbers: Vec<u32> = line
                    .split_whitespace()
                    .map(|n| n.parse().unwrap())
                    .collect();
                (numbers.len() == 3).then(|| numbers[0])
            })
            .collect();
        assert_eq!(
            parents,
            [child.id(), child.id()],
            "{how}: the readers' parent: {text:?}"
        );
        drop(input);
        if how != "the input closes" {
            // Without the flag, the input that closed stops nothing.
            std::thread::sleep(Duration::from_millis(500));
            assert!(
                started.iter().all(|&pid| running(pid)),
                "{how}: a closed input stopped a read that did not ask for it"
            );
            signal(&child, how);
        }
        let status = exited(&mut child);
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut child.stdout.take().unwrap(), &mut out).unwrap();
        let v: Value = serde_json::from_slice(&out).expect("stdout is one JSON document");
        assert_eq!(v["ok"], false, "{how}: {v}");
        assert_eq!(v["error"]["code"], "stopped", "{how}: {v}");
        assert_eq!(status.code(), Some(9), "{how}: {v}");
        let cause = match how {
            "the input closes" => "closed its input",
            "-TERM" => "SIGTERM",
            _ => "Ctrl-C",
        };
        let message = v["error"]["message"].as_str().unwrap();
        assert!(message.contains(cause), "{how}: {message}");
        let hint = v["error"]["hint"].as_str().unwrap();
        assert!(
            hint.contains(&format!(
                "`font reading read {}` reads the 2 sheets that have none",
                sheets.display()
            )),
            "{how}: {hint}"
        );
        // Every reader and every process it started has ended.
        let start = Instant::now();
        while started.iter().any(|&pid| running(pid)) {
            let left: Vec<u32> = started.iter().copied().filter(|&p| running(p)).collect();
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{how}: still running: {left:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            !sheets
                .join("answers")
                .join("a")
                .join("sheet-01.txt")
                .exists()
        );
    }
}
