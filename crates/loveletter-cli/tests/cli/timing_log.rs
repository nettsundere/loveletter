//! CLI blackbox test: with `LOVELETTER_TIMING_LOG=<file>`, every command
//! adds one line to that file: the seconds that it took, its arguments, and
//! the font from `LOVELETTER_FONT` when the command took its font from
//! there. Without the variable, no file is written.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use assert_cmd::Command;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd.env_remove("LOVELETTER_TIMING_LOG");
    cmd.env_remove("LOVELETTER_FONT");
    cmd
}

#[test]
fn every_command_adds_its_time_its_arguments_and_the_font_it_was_given() {
    let dir = tempfile::tempdir().unwrap();
    let font = dir.path().join("font");
    let log = dir.path().join("times.log");
    let out = loveletter()
        .args(["font", "new"])
        .arg(&font)
        .args(["--family", "Timed"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!log.exists(), "no log without the variable");

    // The font on the command line is among the arguments already.
    let out = loveletter()
        .env("LOVELETTER_TIMING_LOG", &log)
        .arg("--font")
        .arg(&font)
        .args(["font", "info"])
        .output()
        .unwrap();
    assert!(out.status.success());
    // The font from the environment gets a column of its own.
    let out = loveletter()
        .env("LOVELETTER_TIMING_LOG", &log)
        .env("LOVELETTER_FONT", &font)
        .args(["glyph", "show", "n"])
        .output()
        .unwrap();
    assert!(out.status.success());

    let text = std::fs::read_to_string(&log).unwrap();
    let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();
    assert_eq!(lines.len(), 2, "{text}");
    for line in &lines {
        let seconds: f64 = line[0].parse().expect("the first column is seconds");
        assert!(seconds >= 0.0, "{text}");
    }
    assert_eq!(lines[0].len(), 2, "{text}");
    assert!(lines[0][1].ends_with("font info"), "{text}");
    assert_eq!(lines[1][1], "glyph show n", "{text}");
    assert_eq!(
        lines[1][2],
        format!("LOVELETTER_FONT={}", font.display()),
        "{text}"
    );
}
