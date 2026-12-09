//! CLI blackbox test: `check` names a font whose outlines another drawing
//! engine drew, and a ligature whose ink lies outside the cells that it
//! spans. The font file is built from the stored outlines, so an outline
//! that the strokes no longer draw ships as it is. A coding ligature shipped
//! with ink 400 units outside its two cells while `check` found nothing.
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
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn code_font(dir: &Path) -> std::path::PathBuf {
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Code", "--monospace", "600"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let font = dir.join("Code.designspace");
    ok(&font, &["glyph", "derive", "--all"]);
    ok(&font, &["font", "add-code-ligatures"]);
    font
}

fn problems(font: &Path, code: &str) -> Vec<Value> {
    ok(font, &["check"])["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["code"] == code)
        .cloned()
        .collect()
}

#[test]
fn check_names_outlines_that_another_engine_drew() {
    let dir = tempfile::tempdir().unwrap();
    let font = code_font(dir.path());
    assert!(problems(&font, "outlines_stale").is_empty());

    // The font as an older build left it.
    let lib = dir.path().join("Code-Regular.ufo").join("lib.plist");
    let text = std::fs::read_to_string(&lib).unwrap();
    let start = text.find("<key>draw_engine</key>").unwrap();
    let end = text[start..].find("</integer>").unwrap() + start + "</integer>".len();
    std::fs::write(&lib, format!("{}{}", &text[..start], &text[end..])).unwrap();

    let stale = problems(&font, "outlines_stale");
    assert_eq!(stale.len(), 1, "{stale:?}");
    assert_eq!(stale[0]["fix"], "font redraw");
    // A checked build refuses to ship them, and a plain build says so.
    let out = dir.path().join("Code.ttf");
    let refused = loveletter()
        .arg("--font")
        .arg(&font)
        .args(["font", "build", "--out", out.to_str().unwrap(), "--check"])
        .output()
        .unwrap();
    let refused: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(
        refused["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("font redraw"),
        "{refused}"
    );
    let plain = ok(&font, &["font", "build", "--out", out.to_str().unwrap()]);
    assert_eq!(plain["outlines_stale"]["fix"], "font redraw", "{plain}");
    // The fix that the problem names takes it away.
    ok(&font, &["font", "redraw"]);
    assert!(problems(&font, "outlines_stale").is_empty());
    let built = ok(
        &font,
        &["font", "build", "--out", out.to_str().unwrap(), "--check"],
    );
    assert!(built.get("outlines_stale").is_none(), "{built}");
}

#[test]
fn check_names_a_ligature_whose_ink_lies_outside_its_cells() {
    let dir = tempfile::tempdir().unwrap();
    let font = code_font(dir.path());
    assert!(problems(&font, "outline_outside_cells").is_empty());
    // Two bars drawn far past the two cells of `==`.
    let strokes = r#"[{"id":"line1-1","role":"crossbar","skeleton":"M -400 435 L 1600 435"},{"id":"line2-1","role":"crossbar","skeleton":"M -400 275 L 1600 275"}]"#;
    ok(
        &font,
        &[
            "glyph",
            "set-skeleton",
            "equal_equal.code",
            "--strokes",
            strokes,
        ],
    );
    let outside = problems(&font, "outline_outside_cells");
    assert_eq!(outside.len(), 1, "{outside:?}");
    assert_eq!(outside[0]["glyph"], "equal_equal.code");
    assert!(
        outside[0]["message"]
            .as_str()
            .unwrap()
            .contains("2 cells of 600"),
        "{outside:?}"
    );
}
