//! Blackbox UI test for Japanese locale forms in the GUI.
//! - Glyph › Make Alternate… with Language forms and a locale makes the
//!   selected glyph the Japanese form of another glyph, the way
//!   `glyph set-locale-form --of --locale ja` does.
//! - The grid labels the form with its locale, and the base with the
//!   locales that it has forms for.
//! - The preview's Language popup sets the line in Japanese, as
//!   `layout --language ja` does.
//! - Remove Alternate takes the form out, and undo brings it back. The grid
//!   scrolls to what Undo and Redo changed.
//! - `font locales` reports the same for the GUI's font as for the CLI's
//!   twin.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_font::AlternateFeature;
use loveletter_font::alternates::AlternateChange;
use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// A Han font in which the Japanese 直 (`uni76F4.ja`, as cjk-basic draws
/// it) is made a glyph of its own again. It is drawn the Japanese way, but
/// it is not yet the form of any glyph.
fn han_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(
        dir,
        "Han",
        "cjk-basic",
        &[&["glyph", "set-locale-form", "uni76F4.ja", "--remove"]],
    )
    .unwrap_or_else(|e| panic!("{e:#}"))
}

/// Open a menu item: on Linux, the item is in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

const LINE: &str = "直";

#[test]
fn make_alternate_sets_a_locale_form_and_the_preview_speaks_its_language() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_font(dir.path());
    // The Japanese forms that cjk-basic brings, except 直's: what the font
    // has once the form is taken out again.
    let template_forms = cli_ok(Some(&ds), &["font", "locales"])["locales"].clone();
    // The same font made by the CLI: what the sheet must write, and the
    // layouts that the preview must show in no language and in Japanese.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = han_font(twin_dir.path());
    let made = cli_ok(
        Some(&twin),
        &[
            "glyph",
            "set-locale-form",
            "uni76F4.ja",
            "--of",
            "uni76F4",
            "--locale",
            "ja",
        ],
    );
    let change: AlternateChange = serde_json::from_value(made["alternate"].clone()).unwrap();
    let made_line = leak(ids::alternate_line(&change));
    let sha = |language: Option<&str>| {
        let mut args = vec!["layout", LINE];
        if let Some(language) = language {
            args.extend(["--language", language]);
        }
        leak(
            cli_ok(Some(&twin), &args)["layout_sha"]
                .as_str()
                .unwrap()
                .to_owned(),
        )
    };
    let plain = sha(None);
    let japanese = sha(Some("ja"));
    assert_ne!(plain, japanese, "the form must change the line");
    let locales = cli_ok(Some(&twin), &["font", "locales"])["locales"].clone();
    assert_eq!(locales[0]["locale"], "ja", "{locales}");

    let locl = leak(ids::alternate_feature_title(AlternateFeature::Locl));
    let japanese_title = leak(ids::locale_title("JAN"));
    let (form_badge, _) = ids::alternate_cell_badge(change.alternate.as_ref().unwrap());
    let (base_badge, _) = ids::forms_cell_badge(&["JAN"]);
    let form_cell = leak(ids::glyph_cell_alternate("uni76F4.ja"));
    let plain_cell = leak(ids::glyph_cell("uni76F4.ja"));
    let base_cell = leak(ids::glyph_cell_forms("uni76F4"));

    let mut steps = vec![Step::Set(ids::EDITOR_GLYPH_FIELD, "uni76F4.ja".into())];
    steps.extend(open(ids::MENU_GLYPH_ALTERNATE));
    steps.extend([
        Step::ExpectPresent(ids::ALTERNATE_SHEET),
        // For `uni76F4.ja`, the sheet proposes `uni76F4`. The locale field
        // is enabled only after Language forms is chosen, and the person
        // picks the locale by name rather than typing a tag.
        Step::ExpectValue(ids::ALTERNATE_OF, "uni76F4".into()),
        Step::ExpectEnabled(ids::ALTERNATE_LANGUAGE, false),
        Step::Set(ids::ALTERNATE_FEATURE, locl.into()),
        Step::ExpectEnabled(ids::ALTERNATE_LANGUAGE, true),
        Step::Set(ids::ALTERNATE_LANGUAGE, japanese_title.into()),
        Step::Press(ids::ALTERNATE_APPLY),
        Step::ExpectValue(ids::STATUS_LABEL, made_line.into()),
        Step::ExpectCli(
            &["glyph", "show", "uni76F4.ja"],
            "/locale_form_of/locale",
            json!("ja"),
        ),
        Step::ExpectCli(
            &["glyph", "show", "uni76F4.ja"],
            "/glyph/alternate/language",
            json!("JAN"),
        ),
        Step::ExpectCli(&["font", "locales"], "/locales", locales.clone()),
        // The grid: the sheet revealed the form, labelled with its locale,
        // beside the base, labelled with the locales that it has forms for.
        Step::ExpectValue(form_cell, form_badge.clone()),
        Step::ExpectValue(base_cell, base_badge),
        // The preview: the line as the CLI lays it out in no language, then
        // in Japanese, chosen from the popover's Language popup.
        Step::Set(ids::PREVIEW_TEXT, LINE.into()),
        Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(plain)),
        Step::Press(ids::PREVIEW_FEATURES),
        Step::Set(ids::PREVIEW_LANGUAGE, japanese_title.into()),
        Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(japanese)),
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::ExpectValue(
                ids::PREVIEW_FEATURES,
                ids::preview_features_title(&[], Some("JAN")),
            )),
        ),
        // Pressed again, the button closes the popover.
        Step::Press(ids::PREVIEW_FEATURES),
    ]);
    // Remove Alternate takes the form out, and undo brings it back. When
    // opened again, the sheet shows the form as it is now.
    steps.extend(open(ids::MENU_GLYPH_ALTERNATE));
    steps.extend([
        Step::ExpectPresent(ids::ALTERNATE_REMOVE),
        Step::ExpectValue(ids::ALTERNATE_FEATURE, locl.into()),
        Step::ExpectValue(ids::ALTERNATE_LANGUAGE, japanese_title.into()),
        Step::Press(ids::ALTERNATE_REMOVE),
        // The sheet closes before the test opens the next menu, as a person
        // would see it close.
        Step::ExpectGone(ids::ALTERNATE_SHEET),
        Step::ExpectCli(
            &["glyph", "show", "uni76F4.ja"],
            "/glyph/alternate",
            Value::Null,
        ),
        Step::ExpectCli(&["font", "locales"], "/locales", template_forms.clone()),
    ]);
    steps.extend(open(ids::MENU_UNDO));
    steps.extend([
        Step::ExpectCli(
            &["glyph", "show", "uni76F4.ja"],
            "/locale_form_of/locale",
            json!("ja"),
        ),
        Step::ExpectCli(&["font", "locales"], "/locales", locales.clone()),
        // Undo shows what it changed. The Remove left the grid at the end,
        // where the form had gone. Undo scrolls the restored form into view
        // beside its base, labelled with its locale.
        Step::ExpectValue(form_cell, form_badge.clone()),
    ]);
    // Redo shows its change too: the form, an ordinary glyph again, at the
    // end of the grid. After one more undo, it is beside its base again.
    steps.extend(open(ids::MENU_REDO));
    steps.extend([
        Step::ExpectCli(
            &["glyph", "show", "uni76F4.ja"],
            "/glyph/alternate",
            Value::Null,
        ),
        Step::ExpectInGrid(plain_cell),
    ]);
    steps.extend(open(ids::MENU_UNDO));
    steps.extend([
        Step::ExpectCli(&["font", "locales"], "/locales", locales.clone()),
        Step::ExpectValue(form_cell, form_badge),
    ]);
    steps.extend(open(ids::MENU_GLYPH_ALTERNATE));
    steps.extend([
        Step::ExpectPresent(ids::ALTERNATE_REMOVE),
        Step::ExpectValue(ids::ALTERNATE_OF, "uni76F4".into()),
        Step::ExpectValue(ids::ALTERNATE_FEATURE, locl.into()),
        Step::ExpectValue(ids::ALTERNATE_LANGUAGE, japanese_title.into()),
        Step::Press(ids::ALTERNATE_CANCEL),
    ]);
    let scenario = Scenario {
        name: "locale_forms",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The GUI's font has every form that the twin has, and its built font
    // sets Japanese text the same way.
    let reply = cli_ok(Some(&ds), &["font", "locales"]);
    assert_eq!(reply["locales"], locales, "{reply}");
    let shaped = cli_ok(Some(&ds), &["shape", LINE, "--language", "ja"]);
    assert_eq!(shaped["glyphs"][0]["glyph"], "uni76F4.ja", "{shaped}");
    let laid = cli_ok(Some(&ds), &["layout", LINE, "--language", "ja"]);
    assert_eq!(laid["layout_sha"], japanese, "{laid}");
}
