//! CLI blackbox test: two angled strokes whose ends nearly meet at one
//! height are drawn where their skeletons are. In a monospace font their
//! outline used to reach far out to both sides (`^^` as a coding ligature).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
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
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

const TWO_CARETS: &str = r#"[{"id":"a","role":"arm","skeleton":"M225,440 L405,700 L585,440"},{"id":"b","role":"arm","skeleton":"M615,440 L795,700 L975,440"}]"#;

fn ink_of_two_carets(monospace: bool) -> (f64, f64) {
    let dir = tempfile::tempdir().unwrap();
    let mut new = loveletter();
    new.args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Two"]);
    if monospace {
        new.args(["--monospace", "600"]);
    }
    let out = new.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let font = dir.path().join("Two.designspace");
    ok(&font, &["glyph", "new", "probe", "--advance", "600"]);
    ok(
        &font,
        &["glyph", "set-skeleton", "probe", "--strokes", TWO_CARETS],
    );
    let bbox = ok(&font, &["glyph", "measure", "probe"])["bbox"].clone();
    (bbox[0].as_f64().unwrap(), bbox[2].as_f64().unwrap())
}

#[test]
fn two_carets_side_by_side_are_drawn_where_their_skeletons_are() {
    // The skeletons span 225 to 975; the pen adds half its width each side.
    for monospace in [false, true] {
        let (left, right) = ink_of_two_carets(monospace);
        assert!(
            left > 100.0 && right < 1100.0,
            "monospace {monospace}: the ink spans {left} to {right}"
        );
    }
}
