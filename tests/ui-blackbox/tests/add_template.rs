//! Blackbox UI test: Font > Add Glyphs from Template… adds the glyphs of a
//! template that the font lacks, in one undo step, as `font add-template`
//! does. A template that the font already has in full cannot be chosen. The
//! counts that the GUI shows afterwards are the ones that the CLI reports.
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
    dir.join("Demo.designspace")
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

fn counts(ds: &Path) -> [usize; 4] {
    let info = cli_ok(Some(ds), &["font", "info"]);
    let c = &info["counts"];
    let n = |k: &str| c[k].as_u64().unwrap() as usize;
    [n("total"), n("placeholder"), n("derived"), n("designed")]
}

#[test]
fn add_glyphs_from_template_adds_what_the_cli_would_in_one_step() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let before = counts(&ds);
    // The CLI reports what the sheet offers: a dry run of the same command
    // names the glyphs that Cyrillic would add.
    let preview = cli_ok(
        Some(&ds),
        &["--dry-run", "font", "add-template", "cyrillic-basic"],
    );
    let adding = preview["added"].as_array().unwrap().len();
    assert!(adding > 0, "{preview}");
    // The last glyph each template adds: a cell the grid must hold
    // afterwards, wherever its row falls.
    let last_added = |preview: &Value| -> &'static str {
        let name = preview["added"].as_array().unwrap().last().unwrap();
        leak(ids::glyph_cell(name.as_str().unwrap()))
    };
    let last_cyrillic = last_added(&preview);
    // And Devanagari, beside the Latin: none of its names or code points
    // are Latin's (its vowels are `deva_a` …, not `a`), so every one of its
    // glyphs is added.
    let deva_preview = cli_ok(
        Some(&ds),
        &["--dry-run", "font", "add-template", "devanagari-basic"],
    );
    let deva_adding = deva_preview["added"].as_array().unwrap().len();
    assert!(deva_adding > 100, "{deva_preview}");
    let last_devanagari = last_added(&deva_preview);
    let with_cyrillic =
        ids::status_line(before[0] + adding, before[1] + adding, before[2], before[3]);
    let after = ids::status_line(
        before[0] + adding + deva_adding,
        before[1] + adding + deva_adding,
        before[2],
        before[3],
    );

    let latin = leak(ids::add_template_choice("latin-basic"));
    let cyrillic = leak(ids::add_template_choice("cyrillic-basic"));
    let kana = leak(ids::add_template_choice("kana-basic"));
    let devanagari = leak(ids::add_template_choice("devanagari-basic"));
    let greek = leak(ids::add_template_choice("greek-basic"));
    let hangul = leak(ids::add_template_choice("hangul-basic"));
    let mut steps = Vec::new();
    // Cancel changes nothing.
    steps.extend(open(ids::MENU_ADD_TEMPLATE));
    steps.push(Step::ExpectPresent(ids::ADD_TEMPLATE_SHEET));
    // The font has every Latin glyph, so Latin has nothing to add and cannot
    // be chosen.
    steps.push(Step::ExpectEnabled(latin, false));
    steps.push(Step::ExpectEnabled(cyrillic, true));
    // Every template that the CLI lists is a choice, the kana one too.
    steps.push(Step::ExpectEnabled(kana, true));
    steps.push(Step::ExpectEnabled(devanagari, true));
    steps.push(Step::ExpectEnabled(greek, true));
    steps.push(Step::ExpectEnabled(hangul, true));
    steps.push(Step::Press(ids::ADD_TEMPLATE_CANCEL));
    steps.push(Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::status_line(before[0], before[1], before[2], before[3]),
    ));
    // Add Cyrillic: the last-change line reports how many glyphs were added.
    steps.extend(open(ids::MENU_ADD_TEMPLATE));
    steps.push(Step::Press(cyrillic));
    steps.push(Step::Press(ids::ADD_TEMPLATE_ADD));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        ids::add_template_line(adding, "cyrillic", &[]),
    ));
    steps.push(Step::ExpectValue(ids::STATUS_LABEL, with_cyrillic.clone()));
    steps.push(Step::ExpectCli(
        &["font", "info"],
        "/counts/total",
        Value::from(before[0] + adding),
    ));
    steps.push(Step::ExpectInGrid(last_cyrillic));
    // Now Cyrillic is in the font too, and cannot be chosen again.
    steps.extend(open(ids::MENU_ADD_TEMPLATE));
    steps.push(Step::ExpectEnabled(cyrillic, false));
    steps.push(Step::Press(ids::ADD_TEMPLATE_CANCEL));
    // Add Devanagari: every one of its glyphs, as the CLI said.
    steps.extend(open(ids::MENU_ADD_TEMPLATE));
    steps.push(Step::Press(devanagari));
    steps.push(Step::Press(ids::ADD_TEMPLATE_ADD));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        ids::add_template_line(deva_adding, "devanagari", &[]),
    ));
    steps.push(Step::ExpectValue(ids::STATUS_LABEL, after.clone()));
    steps.push(Step::ExpectCli(
        &["font", "info"],
        "/counts/total",
        Value::from(before[0] + adding + deva_adding),
    ));
    steps.push(Step::ExpectInGrid(last_devanagari));
    let scenario = Scenario {
        name: "add_template",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The GUI showed what the CLI reports, glyph for glyph.
    let now = counts(&ds);
    assert_eq!(ids::status_line(now[0], now[1], now[2], now[3]), after);
    let font = cli_ok(Some(&ds), &["glyph", "list"]);
    let names = font.to_string();
    for name in preview["added"]
        .as_array()
        .unwrap()
        .iter()
        .chain(deva_preview["added"].as_array().unwrap())
    {
        assert!(names.contains(name.as_str().unwrap()), "{name} missing");
    }
    // One undo step takes each template's glyphs out again.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    let now = counts(&ds);
    assert_eq!(
        ids::status_line(now[0], now[1], now[2], now[3]),
        with_cyrillic
    );
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(counts(&ds), before);
}
