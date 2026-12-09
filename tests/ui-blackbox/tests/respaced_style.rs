//! Blackbox UI test: spacing moves a drawing but does not change it. With
//! the style switcher on Bold, the Spacing window gives H wider
//! sidebearings in Bold alone. Back in Regular, a move in the editor still
//! reaches Bold's H, shifted by Bold's own spacing. The grid does not mark
//! that H as Bold's own drawing. The CLI with `--in-style` reports the state
//! that the app left. A twin family that only the CLI changes ends with the
//! same skeletons.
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

fn new_family(dir: &Path) -> PathBuf {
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
    let ds = dir.join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(
        Some(&ds),
        &[
            "font",
            "add-style",
            "Bold",
            "--location",
            r#"{"Weight":700}"#,
        ],
    );
    cli_ok(
        Some(&ds),
        &[
            "--in-style",
            "Bold",
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":140,"contrast":0.1}"#,
        ],
    );
    ds
}

/// H's skeletons in one style, stroke by stroke.
fn skeletons(ds: &Path, style: &str) -> Vec<String> {
    cli_ok(Some(ds), &["--in-style", style, "glyph", "show", "H"])["glyph"]["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["skeleton"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_style_spaced_its_own_way_still_follows_the_family() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_family(dir.path());
    // The CLI makes the same changes in a twin family first, so the test
    // knows exactly which skeletons the app must produce.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_family(twin_dir.path());
    cli_ok(
        Some(&twin),
        &[
            "--in-style",
            "Bold",
            "glyph",
            "set-sidebearings",
            "H",
            "--left",
            "120",
        ],
    );
    let status = |style: &str| {
        cli_ok(Some(&twin), &["--in-style", style, "glyph", "show", "H"])["glyph"]["status"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let spaced_cell = ids::glyph_cell_text("H", &status("Bold"), false);
    let bold_spaced = skeletons(&twin, "Bold");
    assert_ne!(bold_spaced, skeletons(&twin, "Regular"));
    let moved = cli_ok(
        Some(&twin),
        &[
            "glyph",
            "move-handle",
            "H",
            "--handle",
            "handle-bar-0",
            "--dx",
            "10",
        ],
    );
    assert_eq!(moved["styles"][0]["carried"], true, "{moved}");
    let regular_bar: &'static str = leak(skeletons(&twin, "Regular")[2].clone());
    let bold_bar: &'static str = leak(skeletons(&twin, "Bold")[2].clone());
    assert_ne!(regular_bar, bold_bar, "Bold's bar sits at Bold's place");
    let moved_cell = ids::glyph_cell_text("H", &status("Bold"), false);

    let menu = |item: &'static str| {
        [
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(item),
        ]
    };
    let mut steps = vec![
        // Bold gets its own spacing for H.
        Step::Set(ids::STYLE_POPUP, "Bold".into()),
        Step::ExpectValue(ids::STYLE_POPUP, "Bold".into()),
        Step::Set(ids::EDITOR_GLYPH_FIELD, "H".into()),
    ];
    steps.extend(menu(ids::MENU_SPACING));
    steps.extend([
        Step::ExpectValue(ids::SPACING_GLYPH, "H".into()),
        Step::Set(ids::SPACING_LEFT, "120".into()),
        Step::Press(ids::SPACING_SET_SIDEBEARINGS),
        Step::ExpectCli(
            &["--in-style", "Bold", "glyph", "measure", "H"],
            "/left_sidebearing",
            Value::from(120.0),
        ),
        Step::ExpectCli(
            &["--in-style", "Bold", "glyph", "show", "H"],
            "/overridden",
            Value::Bool(false),
        ),
        Step::ExpectValue(leak(ids::glyph_cell("H")), spaced_cell),
        // Back in Regular, a move in the editor reaches Bold's H at Bold's
        // own position.
        Step::Set(ids::STYLE_POPUP, "Regular".into()),
        Step::ExpectValue(ids::STYLE_POPUP, "Regular".into()),
        Step::Set(ids::EDITOR_GLYPH_FIELD, "H".into()),
        Step::Press(ids::EDITOR_OPEN),
        Step::ExpectPresent(ids::EDITOR_WINDOW),
        Step::Press(leak(ids::handle_id("bar", 0))),
        Step::Key("shift+right"),
        Step::ExpectCli(
            &["glyph", "show", "H"],
            "/glyph/strokes/2/skeleton",
            Value::from(regular_bar),
        ),
        Step::ExpectCli(
            &["--in-style", "Bold", "glyph", "show", "H"],
            "/glyph/strokes/2/skeleton",
            Value::from(bold_bar),
        ),
        Step::ExpectCli(
            &["--in-style", "Bold", "glyph", "show", "H"],
            "/overridden",
            Value::Bool(false),
        ),
        // Bold's grid still shows H as the family's drawing.
        Step::Set(ids::STYLE_POPUP, "Bold".into()),
        Step::ExpectValue(leak(ids::glyph_cell("H")), moved_cell),
    ]);
    let scenario = Scenario {
        name: "respaced_style",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The state that the app left matches what the CLI reports for each
    // style. It also matches the twin family, which only the CLI changed.
    assert_eq!(skeletons(&ds, "Regular"), skeletons(&twin, "Regular"));
    assert_eq!(skeletons(&ds, "Bold"), skeletons(&twin, "Bold"));
    let styles = cli_ok(Some(&ds), &["font", "styles"]);
    assert_eq!(styles["styles"][1]["overridden"], serde_json::json!([]));
}
