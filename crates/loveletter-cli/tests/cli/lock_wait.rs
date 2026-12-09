//! CLI blackbox test: another process holds a font, and a second CLI process
//! waits for it. An edit waits up to `--wait` and succeeds, instead of failing
//! fast with the `Locked` error. A read does not wait for the hold: it reads
//! the font as the last save left it. The test harness itself holds the lock,
//! as a different process from the spawned CLI binary. It takes the same
//! `.loveletter` lock that a change holds while it is worked out, and that the
//! apps take before they kill a command. So the CLI contends with a real file
//! lock across processes, not an in-memory one. The test sits below the UI
//! layer because the contention is between two processes, which no window
//! shows.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

fn loveletter() -> std::process::Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = std::process::Command::new(assert_cmd::cargo::cargo_bin("loveletter"));
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn new_font(dir: &Path) -> PathBuf {
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Demo", "--template", "latin-cursive"])
        .output()
        .unwrap();
    assert!(out.status.success());
    dir.join("Demo.designspace")
}

#[test]
fn an_edit_waits_out_the_hold_and_a_read_goes_ahead() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // The lock lives in `.loveletter` beside the UFO. Make the folder once so
    // that the holder can take the same lock that the CLI will contend for.
    std::fs::create_dir_all(dir.path().join(".loveletter")).unwrap();
    let advance = |width: &str| -> Vec<String> {
        ["glyph", "set-advance", "n", "--advance", width]
            .map(str::to_owned)
            .to_vec()
    };
    let run = |args: &[String]| {
        loveletter()
            .arg("--font")
            .arg(&ds)
            .args(["--wait", "30"])
            .args(args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let width_of_n = |out: std::process::Output| -> f64 {
        let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
        assert!(out.status.success(), "{v}");
        v["result"]["glyph"]["advance"].as_f64().unwrap()
    };
    let before = width_of_n(
        run(&["glyph", "show", "n"].map(str::to_owned))
            .wait_with_output()
            .unwrap(),
    );

    // Another process holds the font, as a long batch does while it works
    // out its change, or an app before it kills a command it started.
    let hold =
        loveletter_font::hold_against_edits(dir.path()).expect("the font lock is free to hold");

    // The edit waits up to 30 seconds instead of the usual two.
    let mut edit = run(&advance("777"));

    // While the lock is held, the edit must be waiting, not gone with `Locked`.
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        edit.try_wait().unwrap().is_none(),
        "the edit failed fast instead of waiting for the held font"
    );

    // A read does not wait: the font's files have not moved, so it reads them
    // as the last save left them, while the lock is still held.
    let started = std::time::Instant::now();
    let shown = run(&["glyph", "show", "n"].map(str::to_owned))
        .wait_with_output()
        .unwrap();
    assert_eq!(width_of_n(shown), before, "the read saw an unsaved change");
    assert!(
        edit.try_wait().unwrap().is_none(),
        "the edit went ahead while the font was held"
    );
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "the read waited for the hold ({:?})",
        started.elapsed()
    );

    // The holder finishes, and the waiting edit then proceeds and succeeds.
    drop(hold);
    let out = edit.wait_with_output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(
        out.status.success() && v["ok"] == true,
        "the edit should succeed once the holder releases: {v}"
    );
    let after = run(&["glyph", "show", "n"].map(str::to_owned))
        .wait_with_output()
        .unwrap();
    assert_eq!(width_of_n(after), 777.0);
}
