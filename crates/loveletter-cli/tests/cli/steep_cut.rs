//! CLI blackbox test: under a serif rule, the end of a curve takes an upright
//! cut. Where the stroke itself runs nearly upright at its end (the breve
//! over й), that cut would run along the stroke and leave a spike, so
//! loveletter cuts square across the stroke there. The breve's ink then
//! stays within a pen width of its skeleton.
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

#[test]
fn an_upright_cut_on_a_nearly_upright_end_leaves_no_spike() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Cut", "--template", "latin-basic"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let font = dir.path().join("Cut.designspace");
    // The pen and the rule of the font in which the owner saw the horns.
    ok(
        &font,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":108,"contrast":0.58,"angle_deg":12,"join":"miter"}"#,
            "--rules",
            r#"{"terminal_default":{"kind":"butt"},"stem_scale":1.0,"hairline_ratio":1.0,"overshoot":10.0,"join_thinning":0.15,"serifs":{"foot":{"kind":"wedge_serif","reach":0.8,"depth":0.3}}}"#,
        ],
    );
    ok(&font, &["glyph", "derive", "brevecomb"]);
    let shown = ok(&font, &["glyph", "show", "brevecomb"]);
    for end in ["start", "end"] {
        assert_eq!(
            shown["terminals"][0][end]["terminal"],
            serde_json::json!({"kind": "flat", "angle_deg": 90.0}),
            "the rule gives the breve's {end} an upright cut"
        );
    }
    // The breve's skeleton tops out at 140. Its ends rise 8 degrees from
    // upright, and the upright cut drew ink up to 231.
    let measured = ok(&font, &["glyph", "measure", "brevecomb"]);
    let top = measured["bbox"][3].as_f64().unwrap();
    assert!(
        top <= 140.0 + 108.0 / 2.0,
        "the breve's ink ends at {top}, more than half a pen above its skeleton"
    );
}
