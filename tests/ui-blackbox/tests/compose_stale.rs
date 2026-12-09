//! Blackbox UI test: Font › Lay Out Stale Han Characters lays out again
//! every composed character that an older layout rule laid out, as `glyph
//! compose --stale` does. 苁 stands as an older rule left it, with 艹 higher,
//! and 明 lacks the rule's version but has its parts in place. The app lays
//! 苁 out again and records the version on 明, in one undo step. The line
//! after the run is the one that the CLI's counts give for a twin font, and
//! the characters come out as the CLI lays them out on the twin.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A Han font with 苁 and 明 composed from their structures.
fn han_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(
        dir,
        "Han",
        "cjk-basic",
        &[
            &["glyph", "compose", "uni82C1", "--ids", "⿱艹从"],
            &["glyph", "compose", "uni660E", "--ids", "⿰日月"],
        ],
    )
    .unwrap_or_else(|e| panic!("{e:#}"))
}

/// The `.glif` file of `name` in the font that `ds` names.
fn glif_of(ds: &Path, name: &str) -> PathBuf {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "glif") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(ds.parent().unwrap(), &mut files);
    let named = format!("name=\"{name}\"");
    files
        .into_iter()
        .find(|p| std::fs::read_to_string(p).unwrap().contains(&named))
        .unwrap_or_else(|| panic!("no file draws {name}"))
}

/// `name` as an older layout rule left it: without the rule's version, and
/// with its first part `lift` units higher when one is given.
fn as_an_older_rule_left_it(ds: &Path, name: &str, lift: Option<f64>) {
    let glif = glif_of(ds, name);
    let mut text = std::fs::read_to_string(&glif).unwrap();
    let start = text
        .find("<key>layout_engine</key>")
        .expect("the layout version in the glyph's lib");
    let end = text[start..].find("</integer>").unwrap() + start + "</integer>".len();
    let start = text[..start].rfind('\n').map_or(start, |at| at + 1);
    let end = text[end..].find('\n').map_or(end, |at| end + at + 1);
    text.replace_range(start..end, "");
    if let Some(lift) = lift {
        // The sixth number of the first part's transform is its height.
        let at = text.find("<key>transform</key>").unwrap();
        let mut from = at;
        for _ in 0..6 {
            from = text[from..].find("<real>").unwrap() + from + "<real>".len();
        }
        let to = text[from..].find("</real>").unwrap() + from;
        let y: f64 = text[from..to].parse().unwrap();
        text.replace_range(from..to, &format!("{}", y + lift));
    }
    std::fs::write(&glif, text).unwrap();
}

fn stale(ds: &Path) {
    as_an_older_rule_left_it(ds, "uni82C1", Some(40.0));
    as_an_older_rule_left_it(ds, "uni660E", None);
}

#[test]
fn lay_out_stale_han_characters_does_what_glyph_compose_stale_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_font(&dir.path().join("app"));
    let twin = han_font(&dir.path().join("twin"));
    stale(&ds);
    stale(&twin);
    let review = cli_ok(Some(&ds), &["font", "review"]);
    assert!(
        review["font"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "layout_stale"),
        "{review}"
    );
    let entries = cli_ok(Some(&ds), &["history"])["entries"]
        .as_array()
        .unwrap()
        .len();

    // What the CLI does on the twin.
    let done = cli_ok(Some(&twin), &["glyph", "compose", "--stale"]);
    let count = |key: &str| done[key].as_u64().unwrap() as usize;
    assert_eq!((count("chosen"), count("composed")), (2, 1), "{done}");
    let line = ids::composed_stale_line(
        count("chosen"),
        count("composed"),
        count("version_updated"),
        &[],
    );
    let components =
        cli_ok(Some(&twin), &["glyph", "show", "uni82C1"])["glyph"]["components"].clone();
    let version = cli_ok(None, &["version"])["layout_engine"].clone();

    let steps = vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_COMPOSE_STALE),
        Step::AwaitValue(ids::LAST_CHANGE_LABEL, line),
        Step::ExpectCli(
            &["glyph", "show", "uni82C1"],
            "/glyph/components",
            components,
        ),
        Step::ExpectCli(
            &["glyph", "show", "uni660E"],
            "/glyph/layout_engine",
            version,
        ),
        // Nothing is stale now, so the review says nothing about the font.
        Step::ExpectCli(&["font", "review"], "/font", json!([])),
        // A second run finds nothing to lay out and writes nothing.
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_COMPOSE_STALE),
        Step::AwaitValue(ids::STATUS_LABEL, ids::composed_stale_line(0, 0, 0, &[])),
    ];
    run(&Scenario {
        name: "compose_stale",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // One undo step, named as the CLI names it.
    let history = cli_ok(Some(&ds), &["history"])["entries"].clone();
    assert_eq!(history.as_array().unwrap().len(), entries + 1, "{history}");
    assert_eq!(
        history[0]["summary"],
        cli_ok(Some(&twin), &["history"])["entries"][0]["summary"]
    );
}
