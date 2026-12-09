//! Blackbox UI test: the preview's axis sliders draw the text between the
//! masters, as `render text --location` draws it at that point. Before a
//! slider moves, the preview is the font's own style.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// The digest of `text` laid out at `location` (the font's own style when
/// `None`), as `render text` replies it.
fn layout_sha(ds: &Path, png: &Path, text: &str, location: Option<&str>) -> String {
    let mut args = vec!["render", "text", text, "--out", png.to_str().unwrap()];
    if let Some(location) = location {
        args.extend(["--location", location]);
    }
    cli_ok(Some(ds), &args)["layout_sha"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn the_preview_draws_between_the_masters_as_render_text_location_does() {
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
    let png = dir.path().join("lo.png");
    let own = layout_sha(&ds, &png, "lo", None);
    let between = layout_sha(&ds, &png, "lo", Some(r#"{"Weight":550}"#));
    assert_ne!(own, between);
    let weight: &'static str = Box::leak(ids::preview_axis("Weight").into_boxed_str());

    run(&Scenario {
        name: "preview_axes",
        font: Some(ds),
        steps: vec![
            Step::Set(ids::PREVIEW_TEXT, "lo".into()),
            Step::AwaitValue(ids::PREVIEW_VIEW, ids::preview_value(&own)),
            // The strip of sliders, which a screen reader names, and the
            // slider of the font's axis in it.
            Step::ExpectPresent(ids::PREVIEW_AXES),
            Step::ExpectPresent(weight),
            Step::Set(weight, "550".into()),
            Step::AwaitValue(ids::PREVIEW_VIEW, ids::preview_value(&between)),
        ],
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
}
