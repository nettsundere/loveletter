//! Blackbox UI test: Glyph > Aperture… opens or closes the mouths of the named
//! glyphs, as `glyph aperture` does. The sheet shows how open the glyph in the
//! field is now. In its own words, it refuses a change that is not a number
//! and a glyph with no mouth. The last-change line reports where each mouth
//! went, and the change is one undo step.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    dir.join("Demo.designspace")
}

/// Open a menu item. On Linux the item is in the popover of the primary menu.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_aperture_sheet_does_what_glyph_aperture_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let aperture = |ds: &Path, g: &str| {
        cli_ok(Some(ds), &["glyph", "measure", g])["aperture"]
            .as_f64()
            .unwrap()
    };
    let c0 = aperture(&ds, "c");

    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "c".into()));
    steps.extend(open(ids::MENU_GLYPH_APERTURE));
    steps.push(Step::ExpectValue(ids::APERTURE_GLYPHS, "c".into()));
    steps.push(Step::ExpectValue(
        ids::APERTURE_NOW,
        ids::aperture_now(Some(c0)),
    ));
    steps.push(Step::Press(ids::APERTURE_CANCEL));

    steps.extend(open(ids::MENU_GLYPH_APERTURE));
    steps.push(Step::Set(ids::APERTURE_BY, "wide".into()));
    steps.push(Step::Press(ids::APERTURE_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::APERTURE_ERROR,
        "number of x-heights".into(),
    ));
    steps.push(Step::Set(ids::APERTURE_GLYPHS, "o".into()));
    steps.push(Step::Set(ids::APERTURE_BY, "0.1".into()));
    steps.push(Step::Press(ids::APERTURE_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::APERTURE_ERROR,
        "no mouth to open or close".into(),
    ));
    steps.push(Step::Set(ids::APERTURE_GLYPHS, "c s".into()));
    steps.push(Step::Set(ids::APERTURE_BY, "-0.05".into()));
    steps.push(Step::Press(ids::APERTURE_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        format!("Aperture: c {c0:.2} \u{2192}"),
    ));
    steps.push(Step::ExpectCli(
        &["history"],
        "/entries/0/summary",
        Value::from("aperture of c, s"),
    ));
    let scenario = Scenario {
        name: "aperture",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The change in the GUI is the change in the CLI: the mouth closed by the amount asked for.
    let c1 = aperture(&ds, "c");
    assert!((c1 - c0 + 0.05).abs() <= 0.011, "{c0} -> {c1}");
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(aperture(&ds, "c"), c0);
}
