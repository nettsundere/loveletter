//! Blackbox UI test: Font > Even the Colour levels the colour across the
//! Han set, the way that `font even` does.
//!
//! Each character has a pen scale: the fraction of the pen width that it is
//! drawn with. The app works out the pen scales off the main thread, in a
//! sheet that shows the progress. It then applies them as one undo step.
//! The last-change line reports how many pen scales were set, and the spread
//! of colour before and after. Once the set is levelled, the score row shows
//! what `font score` reports. The font that the app leaves has the same pen
//! scales as the ones that the CLI set on a copy.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A Han font with every ideograph accepted and drawn with the full pen
/// width, so that there is a set to level. The cjk-basic template is
/// already level: each character has the pen scale that `font even` gives
/// it. So the helper removes those pen scales first.
fn han_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Han",
            "--template",
            "cjk-basic",
        ],
    );
    let ds = dir.join("Han.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    let shown = cli_ok(
        Some(&ds),
        &["glyph", "show", "--all", "--fields", "pen_scale"],
    );
    let whole_pen: Vec<Value> = shown["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| &g["glyph"])
        .filter(|g| g["pen_scale"].is_number())
        .map(|g| serde_json::json!({"op": "set_pen_scale", "glyph": g["name"], "scale": null}))
        .collect();
    assert!(whole_pen.len() > 500, "cjk-basic carries its shares");
    let ops = Value::Array(whole_pen).to_string();
    // The ops go through a file: hundreds of them are longer than a
    // command line may be on Windows.
    let file = dir.join("ops.json");
    std::fs::write(&file, ops).unwrap();
    cli_ok(
        Some(&ds),
        &["batch", "--ops", &format!("@{}", file.display())],
    );
    ds
}

fn score_line(ds: &Path) -> String {
    cli_ok(Some(ds), &["font", "score"])["line"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn evenness(ds: &Path) -> Value {
    cli_ok(Some(ds), &["font", "score"])["evenness"].clone()
}

fn history_len(ds: &Path) -> usize {
    cli_ok(Some(ds), &["history"])["entries"]
        .as_array()
        .unwrap()
        .len()
}

/// Open a menu item. On Linux the item is in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn even_the_colour_is_what_the_cli_font_even_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_font(dir.path());
    let fresh = score_line(&ds);
    let entries = history_len(&ds);

    // The CLI evens a copy of the font first, so that the test knows which
    // lines the window should show.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = han_font(twin_dir.path());
    let evened = cli_ok(Some(&twin), &["font", "even"]);
    let set = evened["evened"].as_array().unwrap().len();
    let held = evened["held"].as_array().unwrap().len();
    assert!(set > 500, "{evened}");
    let (before, after) = (
        evened["spread_before"].as_f64().unwrap(),
        evened["spread_after"].as_f64().unwrap(),
    );
    assert!(after < before, "{evened}");
    let levelled = score_line(&twin);
    assert_ne!(levelled, fresh);

    // For a set this size, the score appears when its background work ends.
    let mut steps = vec![Step::AwaitValue(ids::SCORE_LABEL, fresh)];
    steps.extend(open(ids::MENU_EVEN_COLOUR));
    // The sheet shows the progress, and the window stays responsive meanwhile.
    steps.push(Step::AwaitWork(ids::EVEN_COLOUR_PROGRESS));
    steps.push(Step::ExpectValue(
        ids::LAST_CHANGE_LABEL,
        ids::evened_line(set, held, before, after),
    ));
    steps.push(Step::AwaitValue(ids::SCORE_LABEL, levelled));
    run(&Scenario {
        name: "han_even",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // The app left the same result as the CLI left on the copy: the same
    // set with the same pen scales, as one undo step named for what it did.
    let theirs = evenness(&twin);
    assert_eq!(evenness(&ds), theirs);
    // Ask the copy only once, because each `font score` reads the whole set.
    // Each extreme was dealt with. It was either moved, or held at the edge
    // of the band (or at the pen scale that its white space allows), and the
    // reply says so.
    for end in ["darkest", "lightest"] {
        let name = theirs[end]["glyph"].as_str().unwrap();
        let named = |list: &str| {
            evened[list]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["glyph"] == name)
        };
        assert!(
            named("evened") || named("held"),
            "the {end} character {name} was neither evened nor held: {evened}"
        );
        let mine = cli_ok(Some(&ds), &["glyph", "show", name])["glyph"]["pen_scale"].clone();
        let twins = cli_ok(Some(&twin), &["glyph", "show", name])["glyph"]["pen_scale"].clone();
        assert_eq!(mine, twins, "{name}");
    }
    // The history lists the newest change first.
    assert_eq!(history_len(&ds), entries + 1);
    let newest = cli_ok(Some(&ds), &["history"])["entries"][0].clone();
    assert_eq!(
        newest["summary"],
        format!("even the colour of {set} ideographs"),
        "{newest}"
    );
}
