//! Blackbox UI test: Glyph › Make Alternate… makes the selected glyph an
//! alternate the way `glyph alternate --of --feature` does. The sheet refuses
//! a base that the font lacks before the button is pressed. Remove Alternate
//! takes the alternate out, and undo brings it back. The grid shows the
//! alternate's feature on its cell. The preview's Features popover lays the
//! line out with the alternate on, as `layout --features` does. Add Standard
//! Features in the popover makes small capitals as `font features add smcp`
//! does, and the popover switches them on too.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_font::AlternateFeature;
use loveletter_font::alternates::AlternateChange;
use loveletter_font::feature_forms::FeatureAdded;
use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// A font with a glyph `U.salt` to make an alternate of `U`.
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
    let ds = dir.join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "new", "U.salt", "--advance", "640"]);
    ds
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

const LINE: &str = "Unu";

#[test]
fn make_alternate_is_glyph_alternate_and_the_preview_switches_it_on() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // The CLI makes the same font. It gives what the sheet must write, and
    // the layouts that the preview must show with the feature off and on.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_font(twin_dir.path());
    let made = cli_ok(
        Some(&twin),
        &[
            "glyph",
            "alternate",
            "U.salt",
            "--of",
            "U",
            "--feature",
            "salt",
        ],
    );
    let change: AlternateChange = serde_json::from_value(made["alternate"].clone()).unwrap();
    let made_line = leak(ids::alternate_line(&change));
    let sha = |features: &[&str]| {
        let mut args = vec!["layout", LINE];
        let joined = features.join(",");
        if !features.is_empty() {
            args.push("--features");
            args.push(&joined);
        }
        leak(
            cli_ok(Some(&twin), &args)["layout_sha"]
                .as_str()
                .unwrap()
                .to_owned(),
        )
    };
    let off = sha(&[]);
    let on = sha(&["salt"]);
    assert_ne!(off, on, "the alternate must change the line");
    // Small capitals, made the way the sheet must make them.
    let added = cli_ok(Some(&twin), &["font", "features", "add", "smcp"])["added"].clone();
    let added: Vec<FeatureAdded> = serde_json::from_value(added).unwrap();
    let added_line = leak(ids::features_added_line(&added));
    let small_caps = sha(&["salt", "smcp"]);
    assert_ne!(on, small_caps, "small capitals must change the line");
    let features = cli_ok(Some(&twin), &["font", "features"])["features"].clone();
    let salt = leak(ids::alternate_feature_title(AlternateFeature::Salt));

    let mut steps = vec![Step::Set(ids::EDITOR_GLYPH_FIELD, "U.salt".into())];
    steps.extend(open(ids::MENU_GLYPH_ALTERNATE));
    steps.extend([
        Step::ExpectPresent(ids::ALTERNATE_SHEET),
        // The sheet proposes `U` for `U.salt`. The set name field stays
        // disabled until the feature is a stylistic set.
        Step::ExpectValue(ids::ALTERNATE_OF, "U".into()),
        Step::ExpectEnabled(ids::ALTERNATE_SET_NAME, false),
        // With a base that the font lacks, the button cannot be pressed, and
        // the sheet says why.
        Step::Set(ids::ALTERNATE_OF, "Zz".into()),
        Step::ExpectEnabled(ids::ALTERNATE_APPLY, false),
        Step::ExpectValue(ids::ALTERNATE_ERROR, "The font has no glyph Zz.".into()),
        Step::Set(ids::ALTERNATE_OF, "U".into()),
        Step::ExpectEnabled(ids::ALTERNATE_APPLY, true),
        Step::Set(ids::ALTERNATE_FEATURE, salt.into()),
        Step::Press(ids::ALTERNATE_APPLY),
        Step::ExpectValue(ids::STATUS_LABEL, made_line.into()),
        Step::ExpectCli(
            &["glyph", "show", "U.salt"],
            "/glyph/alternate/of",
            json!("U"),
        ),
        Step::ExpectCli(
            &["glyph", "show", "U.salt"],
            "/glyph/alternate/feature",
            json!("salt"),
        ),
        // The grid shows the alternate's feature on its cell.
        Step::ExpectPresent(leak(ids::glyph_cell_alternate("U.salt"))),
    ]);
    // Remove Alternate takes it out; undo brings it back.
    steps.extend(open(ids::MENU_GLYPH_ALTERNATE));
    steps.extend([
        Step::ExpectPresent(ids::ALTERNATE_REMOVE),
        Step::ExpectValue(ids::ALTERNATE_FEATURE, salt.into()),
        Step::Press(ids::ALTERNATE_REMOVE),
        Step::ExpectCli(
            &["glyph", "show", "U.salt"],
            "/glyph/alternate",
            Value::Null,
        ),
    ]);
    steps.extend(open(ids::MENU_UNDO));
    steps.extend([
        Step::ExpectCli(
            &["glyph", "show", "U.salt"],
            "/glyph/alternate/of",
            json!("U"),
        ),
        // The preview: the line as the CLI lays it out with salt off, then on.
        Step::Set(ids::PREVIEW_TEXT, LINE.into()),
        Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(off)),
        Step::Press(ids::PREVIEW_FEATURES),
        Step::Press(leak(ids::preview_feature("salt"))),
        Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(on)),
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::ExpectValue(
                ids::PREVIEW_FEATURES,
                ids::preview_features_title(&[AlternateFeature::Salt], None),
            )),
        ),
        // Add Standard Features, from the popover: the button is offered once
        // a box is ticked, and it reports what it made.
        // Pressed again the button closes the popover, and a third press
        // opens it once more. (The driver presses through accessibility, so
        // the mouse-down that closes a transient popover is not part of it.)
        Step::Press(ids::PREVIEW_FEATURES),
        Step::Press(ids::PREVIEW_FEATURES),
        Step::Press(ids::PREVIEW_ADD_FEATURES),
        Step::ExpectPresent(ids::ADD_FEATURES_SHEET),
        Step::ExpectEnabled(ids::ADD_FEATURES_APPLY, false),
        Step::Press(leak(ids::add_feature_check("smcp"))),
        Step::ExpectEnabled(ids::ADD_FEATURES_APPLY, true),
        Step::Press(ids::ADD_FEATURES_APPLY),
        Step::ExpectValue(ids::ADD_FEATURES_SUMMARY, added_line.into()),
        Step::Press(ids::ADD_FEATURES_CANCEL),
        // Small capitals switched on beside the alternate.
        Step::Press(ids::PREVIEW_FEATURES),
        Step::Press(leak(ids::preview_feature("smcp"))),
        Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(small_caps)),
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::ExpectValue(
                ids::PREVIEW_FEATURES,
                ids::preview_features_title(
                    &[AlternateFeature::Smcp, AlternateFeature::Salt],
                    None,
                ),
            )),
        ),
        // The GUI's font lists the same features that the CLI's twin does.
        Step::ExpectCli(&["font", "features"], "/features", features),
    ]);
    let scenario = Scenario {
        name: "alternates",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let reply = cli_ok(Some(&ds), &["font", "features"]);
    let features = reply["features"].as_array().unwrap();
    assert!(features.iter().any(|f| f["tag"] == "smcp"), "{reply}");
    let salt = features.iter().find(|f| f["tag"] == "salt").unwrap();
    let alternates = salt["alternates"].as_array().unwrap();
    assert!(
        alternates
            .iter()
            .any(|a| a["glyph"] == "U.salt" && a["of"] == "U"),
        "{reply}"
    );
}
