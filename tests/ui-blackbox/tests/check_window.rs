//! Blackbox UI test for Font > Check…:
//!
//! - The window lists exactly what `loveletter check` and
//!   `loveletter font review` report, worst first, and each row shows its fix.
//!   That includes the findings about the font as a whole and about the open
//!   style beside the family's other styles: here a Bold that draws o
//!   thinner than the Regular does.
//! - Pressing a row opens its glyph in the editor.
//! - When an agent repairs the glyph from the CLI, the open list updates.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The rows that the Check window shows, built from the two commands that an
/// agent runs: `check`'s problems, then the review's findings by severity.
fn rows(ds: &Path) -> Vec<(String, String)> {
    // Each row of a glyph ends with the glyph's open notes, as `note list`
    // reports them. (A note about a word is not attached to its glyphs.)
    let notes = cli_ok(Some(ds), &["note", "list", "--open"])["notes"].clone();
    let noted = |glyph: &str, line: String| -> String {
        let pinned: Vec<u64> = notes
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["target"]["kind"] != "text_run" && n["target"]["glyph"] == glyph)
            .map(|n| n["id"].as_u64().unwrap())
            .collect();
        ids::check_line_noted(&line, &pinned)
    };
    let mut out = Vec::new();
    for p in cli_ok(Some(ds), &["check"])["problems"].as_array().unwrap() {
        out.push((
            p["glyph"].as_str().unwrap().to_owned(),
            noted(
                p["glyph"].as_str().unwrap(),
                ids::check_line(
                    "problem",
                    p["glyph"].as_str().unwrap(),
                    p["message"].as_str().unwrap(),
                    p["fix"].as_str().unwrap(),
                ),
            ),
        ));
    }
    let review = cli_ok(Some(ds), &["font", "review"]);
    for severity in ["high", "medium", "low"] {
        // The findings about the font as a whole, then those beside the
        // family's other styles, name no glyph and come first.
        let font = review["font"].as_array().unwrap();
        for f in font.iter().chain(review["family"].as_array().unwrap()) {
            if f["severity"] == severity {
                out.push((
                    String::new(),
                    ids::check_line(
                        severity,
                        "",
                        f["message"].as_str().unwrap(),
                        f["fix"].as_str().unwrap(),
                    ),
                ));
            }
        }
        for g in review["glyphs"].as_array().unwrap() {
            let glyph = g["glyph"].as_str().unwrap();
            for f in g["findings"].as_array().unwrap() {
                if f["severity"] == severity {
                    out.push((
                        glyph.to_owned(),
                        noted(
                            glyph,
                            ids::check_line(
                                severity,
                                glyph,
                                f["message"].as_str().unwrap(),
                                f["fix"].as_str().unwrap(),
                            ),
                        ),
                    ));
                }
            }
        }
    }
    out
}

fn value(rows: &[(String, String)]) -> String {
    ids::check_value(&rows.iter().map(|(_, l)| l.clone()).collect::<Vec<_>>())
}

const CRACKED: &str = r#"[{"path":"M60,0 L140,0 L140,700 L60,700 Z"},{"path":"M148,200 L460,200 L460,280 L148,280 Z"}]"#;
const MENDED: &str = r#"[{"path":"M60,0 L140,0 L140,700 L60,700 Z"},{"path":"M230,200 L460,200 L460,280 L230,280 Z"}]"#;

#[test]
fn the_check_window_lists_what_check_and_review_report_and_follows_the_font() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    // A Bold whose o is drawn with a third of its pen, thinner than the
    // Regular's: the review asks whether that is on purpose.
    cli_ok(
        Some(&ds),
        &["font", "add-style", "Bold", "--weight", "bold"],
    );
    cli_ok(
        Some(&ds),
        &[
            "glyph",
            "set-pen-scale",
            "o",
            "--scale",
            "0.3",
            "--in-style",
            "Bold",
        ],
    );
    // A k whose arm stops 8 units short of its stem: a crack that the review
    // reports.
    cli_ok(Some(&ds), &["glyph", "bake", "k"]);
    cli_ok(
        Some(&ds),
        &["glyph", "set-outline", "k", "--outline", CRACKED],
    );
    // The person has already written this in a note on k, so k's rows name
    // the note.
    cli_ok(
        Some(&ds),
        &["note", "add", "--glyph", "k", "--text", "arm stops short"],
    );
    let before = rows(&ds);
    assert!(
        before.iter().any(|(g, l)| g == "k" && l.ends_with("#1")),
        "{before:?}"
    );
    let crack = before
        .iter()
        .position(|(g, l)| g == "k" && l.contains("two parts of `k`"))
        .expect("the crack is a row");
    assert!(
        before
            .iter()
            .any(|(g, l)| g.is_empty() && l.contains("Bold is the heavier style")),
        "the Bold's thin o is a row: {before:?}"
    );

    // The list that the window should show once the agent has repaired k. The
    // test works it out on a copy, so the app's font stays untouched until
    // that step runs.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = twin_dir.path().join("Demo.designspace");
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        let entry = entry.unwrap();
        let to = twin_dir.path().join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
    cli_ok(
        Some(&twin),
        &["glyph", "set-outline", "k", "--outline", MENDED],
    );
    let after = rows(&twin);
    assert!(!after.iter().any(|(_, l)| l.contains("two parts of `k`")));

    let scenario = Scenario {
        name: "check_window",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_CHECK),
            Step::ExpectPresent(ids::CHECK_SHEET),
            Step::ExpectValue(ids::CHECK_TABLE, value(&before)),
            Step::ExpectValue(leak(ids::check_row(crack)), before[crack].1.clone()),
            // A row opens its glyph in the editor.
            Step::Press(leak(ids::check_row(crack))),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::ExpectValueContains(ids::EDITOR_VIEW, "editor:k:".into()),
            // An agent repairs k from the CLI, and the open list updates.
            Step::Cli(leak_args(&[
                "glyph",
                "set-outline",
                "k",
                "--outline",
                MENDED,
            ])),
            Step::ExpectValue(ids::CHECK_TABLE, value(&after)),
            // The review runs off the main thread. Once the rows match the
            // font as it is now, the status no longer says "Checking…".
            Step::ExpectValue(ids::CHECK_STATUS, String::new()),
            Step::Press(ids::CHECK_CLOSE),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}

fn leak_args(args: &[&str]) -> &'static [&'static str] {
    let owned: Vec<&'static str> = args.iter().map(|a| leak((*a).to_owned())).collect();
    Box::leak(owned.into_boxed_slice())
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}
