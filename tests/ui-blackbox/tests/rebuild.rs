//! Blackbox UI test: File > Rebuild… replays the recorded changes of the font
//! onto a fresh copy of its template, as `font rebuild` does.
//!
//! - Onto and From choose the base and the first change.
//! - For each choice, the dry run is worked out off the main thread and
//!   listed entry by entry, with the same counts and rows that
//!   `font rebuild --dry-run` gives.
//! - A plan that changes nothing leaves Apply grey.
//! - Cancel while the sheet works leaves the font as it was.
//! - Apply makes the rebuild one undo step, and the font that the app leaves
//!   is the font that the CLI rebuilt on a twin.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A latin-basic font with a short recipe: a skeleton edit, an accepted glyph,
/// a pen, a kern pair and spacing, each as its own change.
fn edited_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(
        dir,
        "Rebuilt",
        "latin-basic",
        &[
            &[
                "glyph",
                "move-handle",
                "n",
                "--handle",
                "handle-arch-1",
                "--dy",
                "20",
            ],
            &["glyph", "derive", "o"],
            &[
                "font",
                "set-style",
                "--pen",
                r#"{"shape":"ellipse","width":90,"contrast":0.2,"angle_deg":30}"#,
            ],
            &["kern", "set", "A", "V", "-60"],
            &[
                "glyph",
                "set-sidebearings",
                "o",
                "--left",
                "40",
                "--right",
                "40",
            ],
        ],
    )
    .unwrap_or_else(|e| panic!("{e:#}"))
}

/// The lines of the sheet for a `font rebuild` reply: the counts, and the rows
/// in the order of the history.
fn lines(reply: &Value) -> (String, String) {
    let count = |k: &str| reply["counts"][k].as_u64().unwrap() as usize;
    let counts = ids::rebuild_counts_line(count("applied"), count("changed"), count("skipped"));
    let mut rows: Vec<(u64, String)> = ["applied", "changed", "skipped"]
        .iter()
        .flat_map(|outcome| {
            reply[*outcome].as_array().unwrap().iter().map(move |e| {
                let id = e["id"].as_u64().unwrap();
                (
                    id,
                    ids::rebuild_row_line(
                        id,
                        e["summary"].as_str().unwrap(),
                        outcome,
                        e["how"].as_str(),
                    ),
                )
            })
        })
        .collect();
    rows.sort_by_key(|(id, _)| *id);
    let rows: Vec<String> = rows.into_iter().map(|(_, line)| line).collect();
    (counts, rows.join("\n"))
}

fn history(ds: &Path) -> Vec<Value> {
    cli_ok(Some(ds), &["history"])["entries"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn rebuild_is_what_the_cli_font_rebuild_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = edited_font(dir.path());
    let entries = history(&ds).len();

    // The CLI runs the dry runs and the rebuild on a twin, so the lines of the sheet are known.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = edited_font(twin_dir.path());
    let onto = ["font", "rebuild", "--onto", "latin-basic"];
    let whole = cli_ok(Some(&twin), &[&onto[..], &["--dry-run"]].concat());
    let (counts, rows) = lines(&whole);
    assert_eq!(whole["counts"]["applied"], 5, "{whole}");
    let third = history(&twin).into_iter().find(|e| e["id"] == 3).unwrap();
    let from_third = format!("#3 {}", third["summary"].as_str().unwrap());
    let part = cli_ok(
        Some(&twin),
        &[&onto[..], &["--from", "3", "--dry-run"]].concat(),
    );
    let (part_counts, part_rows) = lines(&part);
    assert_ne!(part_counts, counts);
    // The whole recipe on its own template leaves the font as it stands. From
    // the third change on, the first two changes are dropped.
    assert_eq!(whole["glyphs"], serde_json::json!([]), "{whole}");
    let rebuilt = cli_ok(Some(&twin), &[&onto[..], &["--from", "3"]].concat());
    let glyphs = rebuilt["glyphs"].as_array().unwrap().len();
    assert!(glyphs > 0, "{rebuilt}");
    assert_eq!(rebuilt["glyphs"], part["glyphs"]);

    let mut steps = vec![
        // Cancel while the dry run is worked out stops it and leaves the font
        // as it was (the history below holds only the change from Apply). How
        // long the sheet shows that it is working depends on the machine, so
        // the test does not check it. The waits below require the app to keep
        // responding while it works.
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_REBUILD),
        Step::Press(ids::REBUILD_CANCEL),
        Step::AwaitWork(ids::REBUILD_SHEET),
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_REBUILD),
        Step::ExpectPresent(ids::REBUILD_SHEET),
        // Onto starts on the font's own template, and From on its first
        // change. On macOS, a popup reports its chosen item as its value.
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::ExpectValue(ids::REBUILD_ONTO, "latin-basic".into())),
        ),
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::ExpectValue(
                ids::REBUILD_FROM,
                ids::rebuild_from_first().into(),
            )),
        ),
        Step::ExpectEnabled(ids::REBUILD_ONTO_FONT, false),
        Step::AwaitValue(ids::REBUILD_SUMMARY, counts.clone()),
        Step::ExpectValue(ids::REBUILD_ROWS, rows.clone()),
        Step::ExpectValue(
            Box::leak(ids::rebuild_row(0).into_boxed_str()),
            rows.lines().next().unwrap().to_owned(),
        ),
        // The whole recipe changes nothing, so there is nothing to apply.
        Step::ExpectEnabled(ids::REBUILD_APPLY, false),
        // From the third change on: its own dry run, which changes glyphs.
        Step::Set(ids::REBUILD_FROM, from_third),
        Step::AwaitValue(ids::REBUILD_SUMMARY, part_counts.clone()),
        Step::ExpectValue(ids::REBUILD_ROWS, part_rows.clone()),
        Step::ExpectEnabled(ids::REBUILD_APPLY, true),
        // Another font needs its path before anything is worked out.
        Step::Set(ids::REBUILD_ONTO, ids::rebuild_onto_font().into()),
        Step::ExpectEnabled(ids::REBUILD_ONTO_FONT, true),
        Step::ExpectEnabled(ids::REBUILD_APPLY, false),
        // Go back to the template from the third change, and press Apply.
        Step::Set(ids::REBUILD_ONTO, "latin-basic".into()),
        Step::AwaitValue(ids::REBUILD_SUMMARY, part_counts),
        Step::ExpectValue(ids::REBUILD_ROWS, part_rows),
        Step::ExpectEnabled(ids::REBUILD_APPLY, true),
        Step::Press(ids::REBUILD_APPLY),
        // The write runs off the main thread while the sheet shows that it is
        // writing. The app responds the whole time, and the sheet closes once
        // the write is done.
        Step::AwaitWork(ids::REBUILD_SHEET),
        Step::ExpectValue(
            ids::LAST_CHANGE_LABEL,
            ids::rebuilt_line("latin-basic", glyphs),
        ),
    ];
    // The Undo item names the rebuild.
    steps.push(Step::OnlyOn(
        Platform::MacOs,
        Box::new(Step::ExpectValue(
            ids::MENU_UNDO,
            ids::undo_caption(Some("rebuild onto latin-basic")),
        )),
    ));
    run(&Scenario {
        name: "rebuild",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // There is one more change, named as the CLI names it, and the glyphs are
    // as the CLI rebuilt them on the twin.
    let mine = history(&ds);
    assert_eq!(mine.len(), entries + 1);
    assert_eq!(mine[0]["summary"], history(&twin)[0]["summary"]);
    assert_eq!(mine[0]["summary"], "rebuild onto latin-basic");
    for glyph in ["n", "o", "A"] {
        assert_eq!(
            cli_ok(Some(&ds), &["glyph", "show", glyph])["glyph"],
            cli_ok(Some(&twin), &["glyph", "show", glyph])["glyph"],
            "{glyph}"
        );
    }
    assert_eq!(
        cli_ok(Some(&ds), &["font", "info"])["style"],
        cli_ok(Some(&twin), &["font", "info"])["style"]
    );
}
