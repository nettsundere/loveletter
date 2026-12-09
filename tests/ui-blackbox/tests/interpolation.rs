//! Blackbox UI test: with the axis slider, the editor draws the glyph between
//! the masters exactly as `render glyph --master` draws it at that master. A
//! handle refuses to move while the drawing is an interpolation. Back at the
//! default location, the glyph is its own again and can be edited.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, place, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The outline that `render glyph` draws for `l`, in the font's own style or
/// at a master.
fn outline_sha(ds: &Path, png: &Path, master: Option<&str>) -> String {
    let mut args = vec!["render", "glyph", "l", "--out", png.to_str().unwrap()];
    if let Some(master) = master {
        args.extend(["--master", master]);
    }
    cli_ok(Some(ds), &args)["outline_sha"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn the_editor_draws_between_the_masters_and_edits_only_the_default() {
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
    // One axis, and a Bold master at its far end with a heavier pen.
    cli_ok(
        Some(&ds),
        &[
            "font",
            "set-axes",
            "--axes",
            r#"[{"name":"Weight","tag":"wght","minimum":400,"default":400,"maximum":700}]"#,
        ],
    );
    let mut style = cli_ok(Some(&ds), &["font", "info"])["style"].clone();
    style["pen"]["width"] = serde_json::json!(130.0);
    cli_ok(
        Some(&ds),
        &[
            "font",
            "set-master",
            "--name",
            "Bold",
            "--location",
            r#"{"Weight":700}"#,
            "--style",
            &style.to_string(),
        ],
    );
    let png = dir.path().join("l.png");
    let default_sha = outline_sha(&ds, &png, None);
    let bold_sha = outline_sha(&ds, &png, Some("Bold"));
    assert_ne!(default_sha, bold_sha);
    let weight = leak(ids::editor_axis("Weight"));
    let read_only =
        ids::editor_read_only_line(&[("Weight".into(), 700.0)], &[("Weight".into(), 400.0)]);

    // `l`'s stem, from the CLI rather than the template.
    let stem = loveletter_ui_blackbox::stroke_handles(&ds, "l", "stem").unwrap();
    let (top, foot) = (stem[0].clone(), stem[1].clone());

    let scenario = Scenario {
        name: "interpolation",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::ExpectValue(ids::EDITOR_VIEW, ids::editor_value("l", &default_sha)),
            // At the Bold end of the axis the canvas draws what the CLI
            // renders with that master.
            Step::Set(weight, "700".into()),
            // The Bold pen's round top rises past the ascender, so the
            // editor also reports the frame that it fits the view to.
            Step::ExpectValueContains(ids::EDITOR_VIEW, ids::editor_value("l", &bold_sha)),
            Step::ExpectValue(ids::EDITOR_STATUS, read_only.clone()),
            // The editor refuses a nudge there in plain words, and nothing
            // moves.
            Step::Press(leak(ids::handle_id("stem", 1))),
            Step::Key("shift+right"),
            Step::ExpectValue(ids::EDITOR_STATUS, read_only),
            Step::ExpectValue(leak(ids::handle_id("stem", 1)), place(foot.x, foot.y)),
            // Back at the default the glyph is its own again, and the same
            // nudge now moves the handle.
            Step::Set(weight, "400".into()),
            // The view keeps the frame that it fitted at the Bold end.
            Step::ExpectValueContains(ids::EDITOR_VIEW, ids::editor_value("l", &default_sha)),
            Step::Key("shift+right"),
            Step::ExpectValue(
                leak(ids::handle_id("stem", 1)),
                place(foot.x + 10.0, foot.y),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI sees one move, made at the default, and nothing from the
    // refused one.
    let moved: Vec<String> = loveletter_ui_blackbox::stroke_handles(&ds, "l", "stem")
        .unwrap()
        .iter()
        .map(loveletter_font::Handle::value)
        .collect();
    assert_eq!(moved, [place(top.x, top.y), place(foot.x + 10.0, foot.y)]);
    let history = cli_ok(Some(&ds), &["history", "--limit", "3"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["summary"].as_str().unwrap())
        .collect();
    assert_eq!(summaries[..2], ["edit strokes of l", "set master Bold"]);
}
