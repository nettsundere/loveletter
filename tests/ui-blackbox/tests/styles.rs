//! Blackbox UI test: one window for a family of styles. The test opens Bold
//! from the style switcher. A move in the editor reaches every style in which
//! the glyph is drawn the same way, as the CLI does without `--only`. "This
//! style only" keeps the next move in Bold, and the grid marks the glyph as
//! Bold's own drawing. Match Family brings the family's drawing back, as
//! `glyph match-family` does. A family-wide edit made from a menu, not the
//! editor, names on the last-change line the styles that it reached, as the
//! CLI's `styles` does. At every step, the CLI with `--style` reports what
//! the app shows.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&std::path::Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn new_family(dir: &std::path::Path) -> std::path::PathBuf {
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
            // A copy of Regular's drawing, so the two styles start equal and
            // a family-wide move can be checked exactly. The pen set next
            // gives Bold its weight.
            "--weight",
            "keep",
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

fn skeleton(ds: &std::path::Path, style: &str) -> String {
    cli_ok(Some(ds), &["--in-style", style, "glyph", "show", "l"])["glyph"]["strokes"][0]["skeleton"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn the_style_switcher_edits_the_family_or_one_style() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_family(dir.path());
    // The CLI makes the same moves in a twin family first, so the test knows
    // exactly the skeletons that the app must produce.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_family(twin_dir.path());
    let before = skeleton(&twin, "Regular");
    let mv = |style: &[&str]| {
        let mut args: Vec<&str> = style.to_vec();
        args.extend([
            "glyph",
            "move-handle",
            "l",
            "--handle",
            "handle-stem-0",
            "--dx",
            "10",
        ]);
        cli_ok(Some(&twin), &args);
    };
    mv(&["--in-style", "Bold"]);
    let family_moved = skeleton(&twin, "Regular");
    assert_ne!(family_moved, before);
    assert_eq!(skeleton(&twin, "Bold"), family_moved);
    mv(&["--in-style", "Bold", "--only"]);
    let bold_own = skeleton(&twin, "Bold");

    let family: &'static str = leak(family_moved.clone());
    let own: &'static str = leak(bold_own.clone());
    let scenario = Scenario {
        name: "styles",
        font: Some(ds.clone()),
        steps: vec![
            // One window for the family: the switcher lists its styles.
            Step::ExpectValue(ids::STYLE_POPUP, "Regular".into()),
            Step::Set(ids::STYLE_POPUP, "Bold".into()),
            Step::ExpectValue(ids::STYLE_POPUP, "Bold".into()),
            Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // Nothing is Bold's own yet, so there is nothing to match.
            Step::ExpectEnabled(ids::EDITOR_STYLE_ONLY, true),
            Step::ExpectEnabled(ids::EDITOR_MATCH_FAMILY, false),
            // All styles: the move reaches Regular too.
            Step::Press(leak(ids::handle_id("stem", 0))),
            Step::Key("shift+right"),
            Step::ExpectCli(
                &["--in-style", "Bold", "glyph", "show", "l"],
                "/glyph/strokes/0/skeleton",
                Value::from(family),
            ),
            Step::ExpectCli(
                &["glyph", "show", "l"],
                "/glyph/strokes/0/skeleton",
                Value::from(family),
            ),
            Step::ExpectCli(
                &["--in-style", "Bold", "glyph", "show", "l"],
                "/overridden",
                Value::Bool(false),
            ),
            // This style only: Bold moves, Regular stays, and the grid shows it.
            Step::Press(ids::EDITOR_STYLE_ONLY),
            Step::Press(leak(ids::handle_id("stem", 0))),
            Step::Key("shift+right"),
            Step::ExpectCli(
                &["--in-style", "Bold", "glyph", "show", "l"],
                "/glyph/strokes/0/skeleton",
                Value::from(own),
            ),
            Step::ExpectCli(
                &["glyph", "show", "l"],
                "/glyph/strokes/0/skeleton",
                Value::from(family),
            ),
            Step::ExpectCli(
                &["--in-style", "Bold", "glyph", "show", "l"],
                "/overridden",
                Value::Bool(true),
            ),
            Step::ExpectValueContains(leak(ids::glyph_cell("l")), "own drawing".into()),
            // Match Family: Bold has the family's drawing of l again.
            Step::ExpectEnabled(ids::EDITOR_MATCH_FAMILY, true),
            Step::Press(ids::EDITOR_MATCH_FAMILY),
            Step::ExpectCli(
                &["--in-style", "Bold", "glyph", "show", "l"],
                "/overridden",
                Value::Bool(false),
            ),
            Step::ExpectCli(
                &["--in-style", "Bold", "glyph", "show", "l"],
                "/glyph/strokes/0/skeleton",
                Value::from(family),
            ),
            Step::ExpectValue(leak(ids::glyph_cell("l")), "l designed".into()),
            // The scope set in the editor shows in the main window. A menu
            // edit made under that scope stays in Bold, and the app reports it.
            Step::ExpectValue(ids::EDIT_SCOPE, ids::edit_scope_line("Bold")),
            // ý, ÿ… are built on y, so Delete Glyph asks first. Keeping them
            // drawn as they are is `glyph delete y --detach`.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "y".into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_DELETE),
            Step::ExpectPresent(ids::DELETE_GLYPH_ALERT),
            Step::Press(ids::DELETE_GLYPH_DETACH),
            Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, ids::only_line("Bold")),
            Step::ExpectCli(&["glyph", "show", "y"], "/glyph/name", Value::from("y")),
            // All styles again, from the main window this time. The scope
            // survives a style switch, so the test clears it before the switch.
            Step::Press(ids::STYLE_ONLY),
            Step::ExpectValue(ids::EDIT_SCOPE, String::new()),
            // Back in the first style there is no family to match.
            Step::Set(ids::STYLE_POPUP, "Regular".into()),
            Step::ExpectValue(ids::STYLE_POPUP, "Regular".into()),
            Step::ExpectEnabled(ids::EDITOR_MATCH_FAMILY, false),
            // A menu edit reaches the other styles too, and the line names
            // the styles that it reached.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "z".into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_DELETE),
            Step::ExpectPresent(ids::DELETE_GLYPH_ALERT),
            Step::Press(ids::DELETE_GLYPH_DETACH),
            Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, "Also in Bold".into()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // For each style, the CLI reports the state that the app left.
    assert_eq!(skeleton(&ds, "Regular"), family_moved);
    assert_eq!(skeleton(&ds, "Bold"), family_moved);
    let styles = cli_ok(Some(&ds), &["font", "styles"]);
    // l matches the family again. The letters built on y were kept as drawn
    // when y was deleted from Bold alone, so they are Bold's own drawing now.
    assert_eq!(
        styles["styles"][1]["overridden"],
        serde_json::json!([
            "yacute",
            "ycircumflex",
            "ydieresis",
            "ydotbelow",
            "ygrave",
            "yhookabove",
            "ytilde"
        ])
    );
    // The menu's delete reached Bold as well.
    for style in ["Regular", "Bold"] {
        let list = cli_ok(Some(&ds), &["--in-style", style, "glyph", "list"]);
        let has_z = list["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["name"] == "z");
        assert!(!has_z, "z is still in {style}");
        // ź, ż, ž stay in every style, each drawn as it was and no longer
        // built on z.
        for kept in ["zacute", "zdotaccent", "zcaron"] {
            let glyph =
                cli_ok(Some(&ds), &["--in-style", style, "glyph", "show", kept])["glyph"].clone();
            assert!(
                glyph["components"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|c| c["base"] != "z"),
                "{kept} in {style}: {glyph}"
            );
        }
    }
    // y was deleted from Bold alone. ý stays in both styles, and Bold's ý no
    // longer places y.
    let bold_yacute = cli_ok(
        Some(&ds),
        &["--in-style", "Bold", "glyph", "show", "yacute"],
    );
    assert!(
        bold_yacute["glyph"]["components"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["base"] != "y"),
        "{bold_yacute}"
    );
    assert!(
        cli_ok(Some(&ds), &["check"])["problems"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["code"] != "missing_reference")
    );
}
