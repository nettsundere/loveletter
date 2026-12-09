//! CLI e2e: `font review --fix` and `glyph review --fix` run the fixes that
//! the findings carry as complete commands, each as its own change, and
//! report the fixes that wait for the designer.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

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

/// A Latin font whose `o` stands with sidebearings of 2: the review names
/// the sidebearings the family gives it, as a command.
fn font_with_a_cramped_o() -> (tempfile::TempDir, PathBuf) {
    let (dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    ok(
        &ds,
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            "2",
            "--right",
            "2",
        ],
    );
    (dir, ds)
}

fn codes_of(review: &Value, glyph: &str) -> Vec<String> {
    review["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["glyph"] == glyph)
        .flat_map(|g| g["findings"].as_array().unwrap().iter())
        .map(|f| f["code"].as_str().unwrap().to_owned())
        .collect()
}

/// The number of the newest change: `history` lists a page of fifty, so the
/// count is read off the newest entry's number, not the page's length.
fn history_len(ds: &Path) -> u64 {
    ok(ds, &["history", "--limit", "1"])["entries"][0]["id"]
        .as_u64()
        .unwrap()
}

#[test]
fn font_review_fix_runs_the_complete_commands_each_as_its_own_change() {
    let (_dir, ds) = font_with_a_cramped_o();
    let before = history_len(&ds);
    let review = ok(&ds, &["font", "review"]);
    assert!(
        codes_of(&review, "o").contains(&"sidebearings_off_family".to_owned()),
        "{review}"
    );

    // A dry run names the commands and changes nothing.
    let dry = ok(&ds, &["--dry-run", "font", "review", "--fix"]);
    let applied = dry["fixes"]["applied"].as_array().unwrap();
    let on_o = applied
        .iter()
        .find(|a| a["glyph"] == "o" && a["code"] == "sidebearings_off_family")
        .unwrap_or_else(|| panic!("{dry}"));
    assert!(
        on_o["command"]
            .as_str()
            .unwrap()
            .starts_with("glyph set-sidebearings o "),
        "{on_o}"
    );
    assert_eq!(history_len(&ds), before);

    // The run applies them, one history entry per command, and the finding
    // is gone.
    let fixed = ok(&ds, &["font", "review", "--fix"]);
    let applied = fixed["fixes"]["applied"].as_array().unwrap();
    assert!(
        applied
            .iter()
            .any(|a| a["glyph"] == "o" && a["code"] == "sidebearings_off_family"),
        "{fixed}"
    );
    assert_eq!(history_len(&ds), before + applied.len() as u64, "{fixed}");
    let after = ok(&ds, &["font", "review"]);
    assert!(
        !codes_of(&after, "o").contains(&"sidebearings_off_family".to_owned()),
        "{after}"
    );
    // Every fix left to the designer says why.
    for skipped in fixed["fixes"]["skipped"].as_array().unwrap() {
        assert!(!skipped["reason"].as_str().unwrap().is_empty(), "{skipped}");
    }
}

#[test]
fn glyph_review_fix_runs_one_glyphs_fixes() {
    let (_dir, ds) = font_with_a_cramped_o();
    let before = history_len(&ds);
    let fixed = ok(&ds, &["glyph", "review", "o", "--fix"]);
    let applied = fixed["fixes"]["applied"].as_array().unwrap();
    assert!(
        applied
            .iter()
            .any(|a| a["code"] == "sidebearings_off_family"),
        "{fixed}"
    );
    assert_eq!(history_len(&ds), before + applied.len() as u64);
    let again = ok(&ds, &["glyph", "review", "o"]);
    assert!(
        !again["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "sidebearings_off_family"),
        "{again}"
    );
}

/// The template places 将 by hand, with the whole 丬 squeezed on its left,
/// though it draws 丬's left form. Accepted, 将 counts as drawn by hand, and
/// the review's fix composes it again in place of that drawing. `--fix`
/// leaves that to the person and says so, not that the fix changes the
/// whole font.
#[test]
fn a_compose_fix_waits_with_its_own_reason() {
    let pen = serde_json::json!({ "shape": "round", "width": 80.0, "contrast": 0.0 }).to_string();
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[&["font", "set-style", "--pen", &pen]],
    );
    ok(&ds, &["glyph", "derive", "uni5C06"]);
    let before = history_len(&ds);
    let fixed = ok(&ds, &["glyph", "review", "uni5C06", "--fix"]);
    let skipped = fixed["fixes"]["skipped"].as_array().unwrap();
    let compose = skipped
        .iter()
        .find(|s| s["code"] == "part_squeezed_on_left")
        .unwrap_or_else(|| panic!("{fixed}"));
    assert_eq!(
        compose["fix"], "glyph compose uni5C06 --ids ⿰丬⿱夕寸 --redraw",
        "{compose}"
    );
    let reason = compose["reason"].as_str().unwrap();
    assert!(
        reason.contains("lays `uni5C06` out again in place of its drawing")
            && reason.contains("look at the glyph, then run the fix yourself"),
        "{reason}"
    );
    // No fix that names one glyph is said to change the whole font.
    for s in skipped {
        let fix = s["fix"].as_str().unwrap();
        if fix.starts_with("glyph compose uni5C06") || fix.starts_with("glyph review") {
            assert!(!s["reason"].as_str().unwrap().contains("whole font"), "{s}");
        }
    }
    // The fix that waits changed nothing.
    let applied = fixed["fixes"]["applied"].as_array().unwrap();
    assert_eq!(history_len(&ds), before + applied.len() as u64, "{fixed}");
    assert!(
        !applied.iter().any(|a| a["code"] == "part_squeezed_on_left"),
        "{fixed}"
    );
}

/// `font balance <glyph>` and `font space <glyph>` change only the glyph
/// that they name, but they work out the change themselves, so `--fix`
/// leaves them to the person. It says so, not that they change the whole
/// font.
#[test]
fn a_font_command_that_names_one_glyph_waits_with_its_own_reason() {
    let pen = serde_json::json!({ "shape": "round", "width": 80.0, "contrast": 0.0 }).to_string();
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[
            &["font", "set-style", "--pen", &pen],
            &["glyph", "derive", "--all"],
        ],
    );
    // 中 off the em: the review stands it back on the em with `font space`.
    ok(
        &ds,
        &["glyph", "set-advance", "uni4E2D", "--advance", "990"],
    );
    let before = history_len(&ds);
    let fixed = ok(
        &ds,
        &["glyph", "review", "uni4E2D", "uni9F9C", "uni5B9F", "--fix"],
    );
    let skipped = fixed["fixes"]["skipped"].as_array().unwrap();
    let reason_of = |code: &str, glyph: &str| {
        let s = skipped
            .iter()
            .find(|s| s["code"] == code && s["glyph"] == glyph)
            .unwrap_or_else(|| panic!("{code} on {glyph}: {fixed}"));
        s["reason"].as_str().unwrap().to_owned()
    };
    let space = reason_of("advance_off_em", "uni4E2D");
    assert!(
        space.contains("`font space` changes only `uni4E2D`")
            && space.contains("the sidebearings and the advance of the font's spacing rule"),
        "{space}"
    );
    let off_centre = reason_of("off_centre", "uni9F9C");
    assert!(
        off_centre.contains("`font balance` changes only `uni9F9C`")
            && off_centre.contains("moves it in its em cell"),
        "{off_centre}"
    );
    let inner = reason_of("inner_space", "uni5B9F");
    assert!(
        inner.contains("`font balance` changes only `uni5B9F`"),
        "{inner}"
    );
    for s in skipped {
        let fix = s["fix"].as_str().unwrap();
        if fix.starts_with("font balance uni") || fix.starts_with("font space uni") {
            assert!(!s["reason"].as_str().unwrap().contains("whole font"), "{s}");
        }
    }
    // The fixes that wait changed nothing.
    let applied = fixed["fixes"]["applied"].as_array().unwrap();
    assert_eq!(history_len(&ds), before + applied.len() as u64, "{fixed}");
}
