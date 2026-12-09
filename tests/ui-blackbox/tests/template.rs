//! Blackbox UI test: a font seeded from the template opens as a full to-do
//! list of placeholders, each drawn greyed with the outline the CLI reports.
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
fn template_seeds_placeholders_the_gui_shows_as_the_cli_reports() {
    let dir = tempfile::tempdir().unwrap();
    let created = cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    assert_eq!(created["template"], "latin-basic");
    let ds = dir.path().join("Demo.designspace");

    // The CLI reports what the first cell must have drawn.
    let shown = cli_ok(Some(&ds), &["glyph", "show", "A"])["glyph"].clone();
    let glyph: loveletter_font::Glyph = serde_json::from_value(strip_effective_pen(shown)).unwrap();
    let sha = loveletter_render::outline_sha(&glyph);
    let info = cli_ok(Some(&ds), &["font", "info"]);
    let counts = &info["counts"];
    let status = ids::status_line(
        counts["total"].as_u64().unwrap() as usize,
        counts["placeholder"].as_u64().unwrap() as usize,
        counts["derived"].as_u64().unwrap() as usize,
        counts["designed"].as_u64().unwrap() as usize,
    );
    // A new font holds the template's to-do list: every glyph is a placeholder.
    let total = counts["total"].as_u64().unwrap() as usize;
    assert!(total > 0);
    assert_eq!(status, ids::status_line(total, total, 0, 0));

    let scenario = Scenario {
        name: "template",
        font: Some(ds),
        steps: vec![
            Step::ExpectPresent(ids::GLYPH_LIST),
            Step::ExpectValue(ids::STATUS_LABEL, status),
            Step::ExpectValue(leak(ids::glyph_cell("A")), "A placeholder".into()),
            Step::ExpectValue(leak(ids::glyph_cell_view("A")), ids::outline_value(&sha)),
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
