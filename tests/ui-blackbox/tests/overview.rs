//! Blackbox UI test: the specimen grid shows every glyph of an open font,
//! in order, with its status, and the drawn outline matches what the CLI
//! reports for the same glyph.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[test]
fn overview_shows_every_glyph_with_status_and_outline() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "none",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    cli_ok(
        Some(&ds),
        &["glyph", "new", "n", "--unicode", "n", "--advance", "520"],
    );
    cli_ok(
        Some(&ds),
        &["glyph", "new", "o", "--unicode", "o", "--advance", "540"],
    );
    let circle = "M 270 0 C 400 0 500 120 500 250 C 500 380 400 500 270 500 C 140 500 40 380 40 250 C 40 120 140 0 270 0 Z";
    let o = serde_json::json!({
        "name": "o",
        "unicodes": ["o"],
        "advance": 540.0,
        "status": "designed",
        "pen": { "shape": "round", "width": 80.0 },
        "outline": [{ "path": circle }],
    });
    cli_ok(Some(&ds), &["glyph", "restore", "--glyph", &o.to_string()]);

    // The CLI reports what the cell must have drawn, and the test checks the
    // cell against it.
    let shown = cli_ok(Some(&ds), &["glyph", "show", "o"])["glyph"].clone();
    let glyph: loveletter_font::Glyph = serde_json::from_value(strip_effective_pen(shown)).unwrap();
    let sha = loveletter_render::outline_sha(&glyph);

    let scenario = Scenario {
        name: "overview",
        font: Some(ds),
        steps: vec![
            Step::ExpectPresent(ids::GLYPH_LIST),
            Step::ExpectValueContains(ids::STATUS_LABEL, "2 glyphs".into()),
            Step::ExpectValueContains(ids::STATUS_LABEL, "1 placeholder".into()),
            Step::ExpectValueContains(ids::STATUS_LABEL, "1 designed".into()),
            Step::ExpectValue(leak(ids::glyph_cell("n")), "n placeholder".into()),
            Step::ExpectValue(leak(ids::glyph_cell("o")), "o designed".into()),
            Step::ExpectValue(leak(ids::glyph_cell_view("o")), ids::outline_value(&sha)),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}

fn strip_effective_pen(mut v: serde_json::Value) -> serde_json::Value {
    if let Some(m) = v.as_object_mut() {
        m.remove("effective_pen");
    }
    v
}
