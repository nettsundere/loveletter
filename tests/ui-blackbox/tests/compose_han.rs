//! Blackbox UI test: Glyph > Compose from Structure… composes a Han
//! character from its ideographic description sequence, the way `glyph
//! compose --ids` does. The sheet proposes the structure saved with the
//! glyph. It refuses an empty or broken sequence and gives the reason. The
//! status row reports what was composed. When an agent redraws a part while
//! the app is watching, the character follows that part. Every placement
//! that the app makes matches the CLI's, from a twin font that went through
//! the same steps.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn han_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Han", "cjk-basic", &[])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

/// The 氵 skeleton moved down 100 units, in the form that an agent would
/// send when it redraws the part.
fn strokes_moved(font: &Path, name: &str, dy: f64) -> String {
    let mut strokes = cli_ok(Some(font), &["glyph", "show", name])["glyph"]["strokes"].clone();
    for s in strokes.as_array_mut().unwrap() {
        let path = s["skeleton"].as_str().unwrap();
        let mut out = Vec::new();
        let mut y_next = false;
        for tok in path.split_whitespace() {
            if tok.chars().all(|c| c.is_ascii_alphabetic()) {
                out.push(tok.to_owned());
                y_next = false;
                continue;
            }
            if y_next {
                let y: f64 = tok.parse().unwrap();
                out.push(format!("{}", y + dy));
            } else {
                out.push(tok.to_owned());
            }
            y_next = !y_next;
        }
        s["skeleton"] = Value::String(out.join(" "));
    }
    strokes.to_string()
}

#[test]
fn a_character_composed_in_the_sheet_is_the_clis_and_follows_its_part() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_font(dir.path());
    let template = cli_ok(Some(&ds), &["glyph", "show", "uni6D77"])["glyph"]["components"].clone();

    // The test runs the steps on the twin first, so it knows every placement.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = han_font(twin_dir.path());
    let composed = cli_ok(
        Some(&twin),
        &["glyph", "compose", "uni6D77", "--ids", "⿰氵每"],
    );
    let squeezed: Vec<String> = composed["parts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p.get("note").is_some())
        .map(|p| p["char"].as_str().unwrap().to_owned())
        .collect();
    let placed = cli_ok(Some(&twin), &["glyph", "show", "uni6D77"])["glyph"]["components"].clone();
    let moved = leak(strokes_moved(&twin, "uni6C35", -100.0));
    let redraw: &'static [&'static str] = Box::leak(Box::new([
        "glyph",
        "set-skeleton",
        "uni6C35",
        "--strokes",
        moved,
    ]));
    cli_ok(Some(&twin), redraw);
    let followed =
        cli_ok(Some(&twin), &["glyph", "show", "uni6D77"])["glyph"]["components"].clone();
    assert_ne!(followed, placed, "the twin's 海 followed its 氵");

    let show = &["glyph", "show", "uni6D77"];
    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "uni6D77".into()));
    // No structure is saved yet; Cancel leaves the glyph as it is.
    steps.extend(open(ids::MENU_GLYPH_STRUCTURE));
    steps.push(Step::ExpectValue(ids::STRUCTURE_FIELD, String::new()));
    steps.push(Step::Press(ids::STRUCTURE_CANCEL));
    steps.push(Step::ExpectCli(show, "/glyph/components", template.clone()));
    // An empty or broken sequence is refused in the sheet, with the reason.
    steps.extend(open(ids::MENU_GLYPH_STRUCTURE));
    steps.push(Step::Set(ids::STRUCTURE_FIELD, String::new()));
    steps.push(Step::Press(ids::STRUCTURE_APPLY));
    steps.push(Step::ExpectValue(
        ids::STRUCTURE_ERROR,
        "Write the structure to compose from, e.g. ⿰氵每.".into(),
    ));
    steps.push(Step::Set(ids::STRUCTURE_FIELD, "⿰氵".into()));
    steps.push(Step::Press(ids::STRUCTURE_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::STRUCTURE_ERROR,
        "Could not compose from the structure".into(),
    ));
    steps.push(Step::ExpectValueContains(
        ids::STRUCTURE_ERROR,
        "⿰ takes 2 parts".into(),
    ));
    // After composing, the status row reports it, and the parts are where
    // the CLI places them.
    steps.push(Step::Set(ids::STRUCTURE_FIELD, "⿰氵每".into()));
    steps.push(Step::Press(ids::STRUCTURE_APPLY));
    steps.push(Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::composed_structure_line("uni6D77", "⿰氵每", &squeezed),
    ));
    steps.push(Step::ExpectCli(
        show,
        "/glyph/structure",
        Value::String("⿰氵每".into()),
    ));
    steps.push(Step::ExpectCli(show, "/glyph/components", placed.clone()));
    // The sheet proposes the saved structure; composing again changes nothing.
    steps.extend(open(ids::MENU_GLYPH_STRUCTURE));
    steps.push(Step::ExpectValue(ids::STRUCTURE_FIELD, "⿰氵每".into()));
    steps.push(Step::Press(ids::STRUCTURE_APPLY));
    steps.push(Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::unchanged_structure_line("uni6D77", "⿰氵每"),
    ));
    // An agent redraws 氵, and the character that the app composed follows it.
    steps.push(Step::Cli(redraw));
    steps.push(Step::ExpectCli(show, "/glyph/components", followed.clone()));
    steps.push(Step::ExpectCli(
        show,
        "/glyph/structure",
        Value::String("⿰氵每".into()),
    ));
    let scenario = Scenario {
        name: "compose_han",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The redraw, then the compose: two undo steps back to the template.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(
        cli_ok(Some(&ds), &["glyph", "show", "uni6D77"])["glyph"]["components"],
        placed
    );
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    let back = cli_ok(Some(&ds), &["glyph", "show", "uni6D77"])["glyph"].clone();
    assert!(back["structure"].is_null());
    assert_eq!(back["components"], template);
}
