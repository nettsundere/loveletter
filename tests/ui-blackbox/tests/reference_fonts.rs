//! Blackbox UI test: Font > Reference Fonts… reads the installed reference
//! fonts as `kern reference show` reads them, off the window's thread. Mark
//! Bad and Clear Mark make the marks that `kern reference mark` makes, and
//! the list follows who votes. Use Their Voice keeps the median voice on
//! the font, as `kern reference show --set` does. The installed fonts are
//! the ones that `LOVELETTER_INSTALLED_FONTS` names, never this machine's.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_font::kern_reference::ReferenceVerdict;
use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

const INSTALLED: &str = "LOVELETTER_INSTALLED_FONTS";

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// The CLI's `result` for `args` on `font`, with the installed fonts read
/// from `installed`.
fn cli_installed(font: &Path, installed: &Path, args: &[&str]) -> Value {
    let out = std::process::Command::new(loveletter_ui_blackbox::cli_binary().unwrap())
        .env(INSTALLED, installed)
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A Latin font in `dir` with every letter drawn.
fn latin_font(dir: &Path, family: &str) -> std::path::PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            family,
            "--template",
            "latin-basic",
        ],
    );
    let ds = dir.join(format!("{family}.designspace"));
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    ds
}

#[test]
fn reference_fonts_are_read_marked_and_voiced_as_the_cli_does() {
    let dir = tempfile::tempdir().unwrap();
    // The one installed reference: a Latin font that kerns the telltale
    // pairs, so it votes.
    let reference = latin_font(&dir.path().join("reference"), "RefDemo");
    for (left, right, value) in [("A", "V", "-50"), ("T", "o", "-30"), ("T", "a", "-40")] {
        cli_ok(Some(&reference), &["kern", "set", left, right, value]);
    }
    let installed = dir.path().join("installed");
    std::fs::create_dir_all(&installed).unwrap();
    let ttf = installed.join("RefDemo.ttf");
    cli_ok(
        Some(&reference),
        &["font", "build", "--out", ttf.to_str().unwrap()],
    );
    let ds = latin_font(&dir.path().join("font"), "Judge");

    let read = cli_installed(&ds, &installed, &["kern", "reference", "show"]);
    assert_eq!(read["voting"], 1, "{read}");
    let row = &read["references"][0];
    let (family, style) = (
        row["family"].as_str().unwrap(),
        row["style"].as_str().unwrap(),
    );
    let votes = ids::references_value(&[ids::reference_line(family, style, true, None, None)]);
    let marked_good = ids::references_value(&[ids::reference_line(
        family,
        style,
        true,
        None,
        Some(ReferenceVerdict::Good),
    )]);
    let marked_bad = ids::references_value(&[ids::reference_line(
        family,
        style,
        false,
        Some("marked bad"),
        Some(ReferenceVerdict::Bad),
    )]);

    let steps = vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_REFERENCE_FONTS),
        Step::ExpectPresent(ids::REFERENCES_SHEET),
        Step::AwaitWork(ids::REFERENCES_READING),
        Step::ExpectValue(ids::REFERENCES_SUMMARY, ids::references_summary(1, 1)),
        Step::ExpectValue(ids::REFERENCES_TABLE, votes.clone()),
        Step::ExpectValue(ids::REFERENCES_MARKS, ids::reference_marks_counted(0, 0)),
        // Nothing is chosen, so no mark can be made yet.
        Step::ExpectEnabled(ids::REFERENCES_BAD, false),
        Step::ExpectEnabled(ids::REFERENCES_SET, true),
        Step::Press(Box::leak(ids::reference_row(0).into_boxed_str())),
        // The reference has no mark to clear.
        Step::ExpectEnabled(ids::REFERENCES_CLEAR, false),
        Step::Press(ids::REFERENCES_BAD),
        Step::AwaitValue(ids::REFERENCES_TABLE, marked_bad),
        Step::ExpectCli(
            &["kern", "reference", "marks"],
            "/marks/0/verdict",
            json!("bad"),
        ),
        Step::ExpectCli(
            &["kern", "reference", "marks"],
            "/marks/0/font",
            json!(ttf.display().to_string()),
        ),
        Step::ExpectValue(ids::REFERENCES_MARKS, ids::reference_marks_counted(0, 1)),
        // No reference votes now, so there is no voice to use.
        Step::ExpectValue(ids::REFERENCES_SUMMARY, ids::references_summary(0, 1)),
        Step::ExpectEnabled(ids::REFERENCES_SET, false),
        Step::Press(ids::REFERENCES_CLEAR),
        Step::AwaitValue(ids::REFERENCES_TABLE, votes),
        Step::ExpectCli(&["kern", "reference", "marks"], "/marks", json!([])),
        // A good mark on a reference that votes already keeps it voting.
        Step::Press(ids::REFERENCES_GOOD),
        Step::AwaitValue(ids::REFERENCES_TABLE, marked_good),
        Step::ExpectCli(
            &["kern", "reference", "marks"],
            "/marks/0/verdict",
            json!("good"),
        ),
        Step::ExpectValue(ids::REFERENCES_MARKS, ids::reference_marks_counted(1, 0)),
        Step::Press(ids::REFERENCES_SET),
        Step::ExpectGone(ids::REFERENCES_SHEET),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::references_voice_line(1)),
        Step::ExpectCli(&["kern", "voice", "show"], "/source", json!("set")),
        Step::ExpectCli(
            &["kern", "voice", "show"],
            "/capitals",
            read["voice"]["capitals"].clone(),
        ),
        // Close leaves the sheet, from the kept readings, with nothing more
        // to do.
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_REFERENCE_FONTS),
        Step::ExpectPresent(ids::REFERENCES_SHEET),
        Step::AwaitWork(ids::REFERENCES_READING),
        Step::Press(ids::REFERENCES_CLOSE),
        Step::ExpectGone(ids::REFERENCES_SHEET),
    ];
    run(&Scenario {
        name: "reference_fonts",
        font: Some(ds),
        steps,
        env: vec![(INSTALLED, installed.display().to_string())],
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
}
