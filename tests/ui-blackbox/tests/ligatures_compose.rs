//! Blackbox UI test: Font > Compose Ligatures… composes the ligatures of a
//! letter the way `font add-ligatures --compose` does. The sheet refuses an
//! empty or unknown letter. Each ligature keeps every piece of each letter
//! (the dot of the i). When an agent changes a letter while the app has the
//! font open, the ligatures follow that letter.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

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
fn composed_ligatures_follow_the_letters_the_cli_changes() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    let advance = |name: &str| {
        cli_ok(Some(&ds), &["glyph", "show", name])["glyph"]["advance"]
            .as_f64()
            .unwrap()
    };
    let t = advance("t");

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_COMPOSE_LIGATURES));
    steps.push(Step::ExpectValue(ids::COMPOSE_LETTER, "f".into()));
    steps.push(Step::Press(ids::COMPOSE_CANCEL));
    steps.extend(open(ids::MENU_COMPOSE_LIGATURES));
    steps.push(Step::Set(ids::COMPOSE_LETTER, String::new()));
    steps.push(Step::Press(ids::COMPOSE_APPLY));
    steps.push(Step::ExpectValue(
        ids::COMPOSE_ERROR,
        "Name the letter whose ligatures to compose.".into(),
    ));
    steps.push(Step::Set(ids::COMPOSE_LETTER, "zz".into()));
    steps.push(Step::Press(ids::COMPOSE_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::COMPOSE_ERROR,
        "Could not compose the ligatures".into(),
    ));
    steps.push(Step::Set(ids::COMPOSE_LETTER, "f".into()));
    steps.push(Step::Press(ids::COMPOSE_APPLY));
    steps.push(Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::composed_line(10, "f", &[]),
    ));
    steps.push(Step::ExpectCli(
        &["glyph", "show", "f_t"],
        "/glyph/composed",
        Value::Bool(true),
    ));
    // Each letter goes in whole: the fi that the app composed keeps the dot of
    // the i.
    steps.push(Step::ExpectCli(
        &["glyph", "show", "f_i"],
        "/glyph/strokes/3/id",
        json!("i-dot"),
    ));
    // An agent widens f; the ligatures that the app composed follow it.
    steps.push(Step::Cli(&[
        "glyph",
        "set-advance",
        "f",
        "--advance",
        "420",
    ]));
    steps.push(Step::ExpectCli(
        &["glyph", "show", "f_t"],
        "/glyph/advance",
        json!(420.0 + t),
    ));
    let scenario = Scenario {
        name: "ligatures_compose",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let fi = cli_ok(Some(&ds), &["glyph", "show", "f_i"])["glyph"].clone();
    assert_eq!(fi["composed"], true);
    assert_eq!(fi["ligature_of"], json!(["f", "i"]));
    // Two undo steps, one for the widening and one for the compose, return the
    // font to the template.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(advance("f_t"), advance("f") + t);
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(
        cli_ok(Some(&ds), &["glyph", "show", "f_i"])["glyph"]["composed"],
        false
    );
}
