//! Blackbox UI test: the editor's End menu and the line under it. The font
//! has a serif rule. Pressing the first point of n's stem shows the end as
//! Plain, drawn with the rule's head serif. Choosing Beak sets that end on
//! the stroke, as `glyph set-end` does. Bare keeps the end without a serif,
//! and Plain returns it to the rule.
//! The start of the arch, which runs into the stem, shows as a join. The
//! CLI's `glyph show` reports the same at every step.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&std::path::Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[test]
fn the_end_menu_shows_the_rule_and_sets_one_end() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    let rules = serde_json::json!({
        "terminal_default": {"kind": "butt"},
        "stem_scale": 1.0,
        "hairline_ratio": 1.0,
        "overshoot": 10.0,
        "join_thinning": 0.15,
        "serifs": {
            "foot": {"kind": "bracketed_serif", "reach": 0.45, "depth": 0.2, "bracket": 0.35}
        }
    });
    cli_ok(
        Some(&ds),
        &["font", "set-style", "--rules", &rules.to_string()],
    );
    // n's stem is its first stroke and starts at the x-height.
    let n = cli_ok(Some(&ds), &["glyph", "show", "n"]);
    assert_eq!(n["terminals"][0]["stroke"], "stem", "{n}");
    assert_eq!(n["terminals"][0]["start"]["kind"], "head", "{n}");

    let scenario = Scenario {
        name: "serif_end",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "n".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // Nothing selected: nothing to set, and the line says what to do.
            Step::ExpectEnabled(ids::EDITOR_END, false),
            Step::ExpectValue(ids::EDITOR_END_SOURCE, ids::end_source_line(None)),
            // The stem's top: the rule draws it with the head serif.
            Step::Press(leak(ids::handle_id("stem", 0))),
            Step::ExpectEnabled(ids::EDITOR_END, true),
            Step::ExpectValue(
                ids::EDITOR_END,
                ids::end_choice_caption("Plain (the font decides)"),
            ),
            Step::ExpectValue(
                ids::EDITOR_END_SOURCE,
                ids::end_source_line(Some(("Bracketed serif", "rule", Some("head")))),
            ),
            // Beak on this end only: the stroke now records it.
            Step::Set(ids::EDITOR_END, ids::end_choice_caption("Beak")),
            Step::ExpectCli(
                &["glyph", "show", "n"],
                "/terminals/0/start/terminal/kind",
                Value::from("beak"),
            ),
            Step::ExpectCli(
                &["glyph", "show", "n"],
                "/terminals/0/start/from",
                Value::from("stroke"),
            ),
            Step::ExpectValue(
                ids::EDITOR_END_SOURCE,
                ids::end_source_line(Some(("Beak", "stroke", None))),
            ),
            // Bare: the end stays without a serif, against the rule.
            Step::Set(ids::EDITOR_END, ids::end_choice_caption("Bare (no serif)")),
            Step::ExpectCli(
                &["glyph", "show", "n"],
                "/terminals/0/start/terminal/kind",
                Value::from("bare"),
            ),
            Step::ExpectValue(
                ids::EDITOR_END_SOURCE,
                ids::end_source_line(Some(("Bare (no serif)", "stroke", None))),
            ),
            // Plain again: the rule sets the end.
            Step::Set(
                ids::EDITOR_END,
                ids::end_choice_caption("Plain (the font decides)"),
            ),
            Step::ExpectCli(
                &["glyph", "show", "n"],
                "/terminals/0/start/from",
                Value::from("rule"),
            ),
            // The arch's start runs into the stem: a join, no serif.
            Step::Press(leak(ids::handle_id("arch", 0))),
            Step::ExpectValue(
                ids::EDITOR_END_SOURCE,
                ids::end_source_line(Some(("Butt", "rule", Some("joined")))),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reports what the editor left: the rule again sets the stem's
    // top, and nothing else changed.
    let n = cli_ok(Some(&ds), &["glyph", "show", "n"]);
    assert!(n["glyph"]["strokes"][0]["start"].is_null(), "{n}");
}
