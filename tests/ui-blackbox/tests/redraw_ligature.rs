//! Blackbox UI test: a stale ligature and Glyph › Redraw Ligature.
//!
//! A ligature is drawn from a letter that has since been redrawn. Font ›
//! Check… lists it under the name that `glyph review` uses
//! (`ligature_stale`). Glyph › Redraw Ligature draws it from its letters
//! again, exactly as `glyph redraw-ligature` does:
//! - the rows disappear;
//! - the menu offers the item only for a ligature of letters;
//! - a second press changes nothing and reports that;
//! - the CLI reads the same glyph afterwards.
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

fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

fn open(item: &'static str) -> [Step; 2] {
    [open_menu_on_linux(), Step::Press(item)]
}

/// The rows that the Check window shows, built from the two commands that
/// an agent runs: the problems from `check`, then the review's findings by
/// severity.
fn rows(ds: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for p in cli_ok(Some(ds), &["check"])["problems"].as_array().unwrap() {
        out.push((
            p["glyph"].as_str().unwrap().to_owned(),
            ids::check_line(
                "problem",
                p["glyph"].as_str().unwrap(),
                p["message"].as_str().unwrap(),
                p["fix"].as_str().unwrap(),
            ),
        ));
    }
    let review = cli_ok(Some(ds), &["font", "review"]);
    for severity in ["high", "medium", "low"] {
        for g in review["glyphs"].as_array().unwrap() {
            let glyph = g["glyph"].as_str().unwrap();
            for f in g["findings"].as_array().unwrap() {
                if f["severity"] == severity {
                    out.push((
                        glyph.to_owned(),
                        ids::check_line(
                            severity,
                            glyph,
                            f["message"].as_str().unwrap(),
                            f["fix"].as_str().unwrap(),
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

/// Both strokes of the template's `s`, redrawn. The ligature that was made
/// from the old `s` is now out of date.
const S_REDRAWN: &str = r#"[{"id":"entry","role":"stem","skeleton":"M 0 30 C 110 200 80 340 150 510","start":{"kind":"round"},"end":null,"width":{"kind":"uniform"}},{"id":"body","role":"bowl","skeleton":"M 150 510 C 220 400 250 320 240 200 C 237.4 125 235 25 160 25 C 122.7 25 113.9 61.5 90 90 C 170.3 43.6 260.4 -41 320 30","start":{"kind":"round"},"end":{"kind":"round"},"width":{"kind":"uniform"}}]"#;

#[test]
fn redraw_ligature_clears_the_stale_ligature_the_check_window_names() {
    let dir = tempfile::tempdir().unwrap();
    // A ligature of two s gets a width of its own, so it stops following its
    // letters. Then the s is redrawn, and the ligature is stale.
    let ds = loveletter_ui_blackbox::made_font(
        dir.path(),
        "Demo",
        "latin-cursive",
        &[
            &["glyph", "derive", "--all"],
            &["glyph", "new", "s_s", "--ligature-of", "s,s"],
            &["glyph", "set-advance", "s_s", "--advance", "700"],
            &["glyph", "set-skeleton", "s", "--strokes", S_REDRAWN],
        ],
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(
        cli_ok(Some(&ds), &["glyph", "show", "s_s"])["glyph"]["composed"],
        false
    );
    let before = rows(&ds);
    let stale: Vec<usize> = before
        .iter()
        .enumerate()
        .filter(|(_, (g, l))| g == "s_s" && l.contains("`s` was drawn again after this ligature"))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(stale.len(), 2, "{before:?}");

    // What the list should show once the ligature is drawn from its letters
    // again. The test works this out on a copy, so that the font open in the
    // app stays untouched.
    let twin_dir = tempfile::tempdir().unwrap();
    copy_dir(dir.path(), twin_dir.path());
    let twin = twin_dir.path().join("Demo.designspace");
    let redrawn = cli_ok(Some(&twin), &["glyph", "redraw-ligature", "s_s"]);
    assert_eq!(redrawn["redrawn"], serde_json::json!(["s_s"]), "{redrawn}");
    let after = rows(&twin);
    assert!(
        !after
            .iter()
            .any(|(_, l)| l.contains("`s` was drawn again after this ligature"))
    );

    let redrew = loveletter_font::compose::Redraw {
        op: None,
        redrawn: vec!["s_s".into()],
        unchanged: Vec::new(),
        kept: Vec::new(),
    };
    let unchanged = loveletter_font::compose::Redraw {
        op: None,
        redrawn: Vec::new(),
        unchanged: vec!["s_s".into()],
        kept: Vec::new(),
    };

    // The menu offers the item only for a ligature of letters, not for a
    // letter. On Linux the item is in the primary menu's popover. It is in
    // the accessibility tree only while the menu is open. The test then
    // chooses an item of the open menu, which closes the menu, as on macOS.
    let mut steps = vec![
        Step::Set(ids::EDITOR_GLYPH_FIELD, "s".into()),
        open_menu_on_linux(),
        Step::ExpectEnabled(ids::MENU_GLYPH_REDRAW_LIGATURE, false),
        // The Check window names the stale ligature the same way that
        // `glyph review` does.
        Step::Press(ids::MENU_CHECK),
        Step::ExpectPresent(ids::CHECK_SHEET),
        Step::ExpectValue(ids::CHECK_TABLE, value(&before)),
        Step::ExpectValue(leak(ids::check_row(stale[0])), before[stale[0]].1.clone()),
        Step::Press(ids::CHECK_CLOSE),
        Step::Set(ids::EDITOR_GLYPH_FIELD, "s_s".into()),
        open_menu_on_linux(),
        Step::ExpectEnabled(ids::MENU_GLYPH_REDRAW_LIGATURE, true),
        // Redraw Ligature does what `glyph redraw-ligature s_s` does. It makes
        // one change, which the status row reports and the history records.
        Step::Press(ids::MENU_GLYPH_REDRAW_LIGATURE),
    ];
    steps.extend([
        Step::ExpectValue(ids::STATUS_LABEL, ids::redraw_ligature_line(&redrew)),
        Step::ExpectCli(
            &["history"],
            "/entries/0/summary",
            serde_json::json!("redraw ligature s_s from its letters"),
        ),
    ]);
    // The open list updates, and the rows are gone.
    steps.extend(open(ids::MENU_CHECK));
    steps.extend([
        Step::ExpectPresent(ids::CHECK_SHEET),
        Step::ExpectValue(ids::CHECK_TABLE, value(&after)),
        Step::ExpectValue(ids::CHECK_STATUS, String::new()),
        Step::Press(ids::CHECK_CLOSE),
    ]);
    // The ligature is already drawn from its letters, so a second press
    // changes nothing.
    steps.extend(open(ids::MENU_GLYPH_REDRAW_LIGATURE));
    steps.push(Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::redraw_ligature_line(&unchanged),
    ));

    let scenario = Scenario {
        name: "redraw_ligature",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reads exactly what the menu did. The ligature is drawn from its
    // letters as they are now and follows them. The review has nothing left
    // to report. The history holds one change, made by the app.
    let lig = cli_ok(Some(&ds), &["glyph", "show", "s_s"])["glyph"].clone();
    assert_eq!(lig["composed"], true, "{lig}");
    assert_eq!(lig["ligature_of"], serde_json::json!(["s", "s"]));
    let s_advance = cli_ok(Some(&ds), &["glyph", "show", "s"])["glyph"]["advance"]
        .as_f64()
        .unwrap();
    assert_eq!(lig["advance"].as_f64().unwrap(), 2.0 * s_advance);
    let findings = cli_ok(Some(&ds), &["glyph", "review", "s_s"])["findings"].clone();
    assert!(
        !findings
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "ligature_stale"),
        "{findings}"
    );
    assert_eq!(rows(&ds), after);
    let history = cli_ok(Some(&ds), &["history"]);
    assert_eq!(
        history["entries"][0]["summary"],
        "redraw ligature s_s from its letters"
    );
    assert_eq!(
        history["entries"][0]["actor"],
        loveletter_ui_blackbox::gui_actor()
    );
    // The copy that the CLI redrew is the same font as the app's.
    assert_eq!(
        cli_ok(Some(&twin), &["glyph", "show", "s_s"])["glyph"]["strokes"],
        lig["strokes"]
    );
}
