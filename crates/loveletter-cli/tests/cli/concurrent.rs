//! CLI blackbox tests: an agent's commands never wait for a window that
//! watches the font.
//!
//! Two agents take turns on one font. Every change from both of them lands,
//! in order, with no `locked` reply. The window here is `loveletter watch`,
//! which polls the font and loads changes exactly as the apps do.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin("loveletter"));
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn new_font(dir: &Path) -> PathBuf {
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Demo", "--template", "latin-basic"])
        .output()
        .unwrap();
    assert!(out.status.success());
    dir.join("Demo.designspace")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

#[test]
fn two_agents_take_turns_beside_a_watcher_and_neither_waits() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // The window is a watcher that polls the font every half second, long
    // enough to see every change. It reports each change as the apps'
    // last-change line does. It ends by itself, so its coverage is kept.
    //
    // How long the six turns take depends on the machine. An instrumented
    // build in a loaded container takes over a second to start the CLI. So
    // the test times one call first and sizes the window from it, with a
    // minimum of twelve seconds.
    let started = std::time::Instant::now();
    ok(&ds, &["glyph", "show", "a"]);
    let call = started.elapsed().as_secs_f64();
    let window = (1.5 + 6.0 * (2.0 * call + 0.6) + 2.0).ceil().max(12.0);
    let watcher = loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["watch", "--timeout", &format!("{window}")])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // Wait until the watcher has opened the font.
    std::thread::sleep(Duration::from_millis(1500));

    let widths = [510, 520, 530, 540, 550, 560];
    for (i, width) in widths.iter().enumerate() {
        let actor = if i % 2 == 0 { "agent-a" } else { "agent-b" };
        // With `--wait 0`, the command fails at once with `locked` if the
        // watcher held the font, even for a moment.
        let width = width.to_string();
        let out = loveletter()
            .arg("--font")
            .arg(&ds)
            .args(["--actor", actor, "--wait", "0"])
            .args(["glyph", "set-advance", "a", "--advance", &width])
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
        assert!(
            out.status.success() && v["ok"] == true,
            "{actor}'s change met a wait or a fault: {v}"
        );
        assert_eq!(
            v["result"]["glyph"]["advance"].as_f64(),
            Some(f64::from(widths[i]))
        );
        // The watcher polls between the turns.
        std::thread::sleep(Duration::from_millis(600));
    }

    // Every change landed in order, each under the name of its agent.
    let history = ok(&ds, &["history", "--limit", "6"]);
    let entries = history["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 6);
    for (newest_first, entry) in entries.iter().enumerate() {
        let i = 5 - newest_first;
        let actor = if i % 2 == 0 { "agent-a" } else { "agent-b" };
        assert_eq!(entry["actor"], actor, "{entry}");
        assert_eq!(
            entry["summary"],
            format!("set advance of a to {}", widths[i]),
            "{entry}"
        );
        assert_eq!(entry["applied"], true, "{entry}");
    }
    assert_eq!(
        ok(&ds, &["glyph", "show", "a"])["glyph"]["advance"].as_f64(),
        Some(560.0)
    );

    // The watcher followed along. It reported exactly those changes in order,
    // and the last one it reported is the last change made.
    let out = watcher.wait_with_output().unwrap();
    let seen: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|v| v.get("changed").is_some())
        .collect();
    assert!(!seen.is_empty(), "the watcher saw no change");
    let cursors: Vec<u64> = seen
        .iter()
        .map(|c| c["changed"]["cursor"].as_u64().unwrap())
        .collect();
    assert!(cursors.windows(2).all(|w| w[0] < w[1]), "{cursors:?}");
    let last = seen.last().unwrap();
    assert_eq!(last["changed"]["summary"], "set advance of a to 560");
    assert_eq!(last["changed"]["actor"], "agent-b");
    for change in &seen {
        let summary = change["changed"]["summary"].as_str().unwrap();
        assert!(
            widths
                .iter()
                .any(|w| summary == format!("set advance of a to {w}")),
            "{change}"
        );
    }
}
