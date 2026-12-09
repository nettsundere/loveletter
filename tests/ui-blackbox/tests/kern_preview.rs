//! Blackbox UI test: Kern > Set Pair… draws the pair at the value being typed,
//! before anything is written, with the layout that `kern try` reports for
//! that value. After Apply, in a font whose kerning follows its shapes, the
//! sheet names the pairs that the voice kerned again along with the hand
//! pair, as `kern set` names them under `rekerned_pairs`. Keep Only This Pair
//! takes that kerning back and keeps the pair, as `kern set --no-rekern`
//! does. Nielsen 1 and 3: the person sees the value and what else moved, and
//! can keep only what they asked for.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A font with every glyph drawn and kerned, so that a hand pair makes others kerned again.
fn kerned_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(
        dir,
        "Demo",
        "latin-basic",
        &[&["glyph", "derive", "--all"], &["kern", "auto"]],
    )
    .unwrap_or_else(|e| panic!("{e:#}"))
}

/// Open a menu item. On Linux the item is in the popover of the primary menu.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

/// The pairs that a dry-run `kern set` reports the voice would move, as the
/// sheet names them.
fn moves(reply: &Value) -> Vec<loveletter_font::KernMove> {
    reply["rekerned_pairs"]
        .as_array()
        .expect("the pairs that would move")
        .iter()
        .map(|p| loveletter_font::KernMove {
            left: p["left"].as_str().unwrap().to_owned(),
            right: p["right"].as_str().unwrap().to_owned(),
            before: p["before"].as_f64(),
            after: p["after"].as_f64(),
        })
        .collect()
}

#[test]
fn the_kern_sheet_previews_the_value_and_names_what_else_moved() {
    let dir = tempfile::tempdir().unwrap();
    let ds = kerned_font(dir.path());
    // What the preview must draw at −60: the layout that `kern try` reports.
    let picture = dir.path().join("try.png");
    let tried = cli_ok(
        Some(&ds),
        &[
            "kern",
            "try",
            "T",
            "o",
            "--values",
            "-60",
            "--out",
            picture.to_str().unwrap(),
        ],
    );
    let sha = tried["candidates"][0]["layout_sha"]
        .as_str()
        .unwrap()
        .to_owned();
    let at_rest = cli_ok(Some(&ds), &["layout", "To"])["layout_sha"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(sha, at_rest);
    // What Apply must report: the pairs that the voice would move, with nothing saved.
    let dry = cli_ok(Some(&ds), &["--dry-run", "kern", "set", "T", "o", "-60"]);
    let would = moves(&dry);
    assert!(!would.is_empty(), "{dry}");
    let line = ids::kern_set_rekerned_line(&would);
    // What Keep Only This Pair must leave: the same font with the pair set and
    // nothing kerned again, as `kern set --no-rekern` leaves it.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = kerned_font(twin_dir.path());
    // Set as the app sets it: `kern list` names who set each pair.
    cli_ok(
        Some(&twin),
        &[
            "--actor",
            loveletter_ui_blackbox::gui_actor(),
            "--no-rekern",
            "kern",
            "set",
            "T",
            "o",
            "-60",
        ],
    );
    let kept_only = cli_ok(Some(&twin), &["kern", "list"])["pairs"].clone();
    let table = cli_ok(Some(&ds), &["kern", "list"])["pairs"].clone();
    assert_ne!(kept_only, table);

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_KERN_SET));
    // There is nothing to draw until the fields name a pair.
    steps.push(Step::ExpectValue(
        ids::KERN_SET_PREVIEW,
        ids::preview_value("-"),
    ));
    steps.push(Step::Set(ids::KERN_SET_LEFT, "T".into()));
    steps.push(Step::Set(ids::KERN_SET_RIGHT, "o".into()));
    steps.push(Step::Set(ids::KERN_SET_VALUE, "-60".into()));
    // The pair at −60, before anything is written.
    steps.push(Step::AwaitValue(
        ids::KERN_SET_PREVIEW,
        ids::preview_value(&sha),
    ));
    steps.push(Step::ExpectCli(
        &["kern", "get", "T", "o"],
        "/by_hand",
        Value::from(false),
    ));
    // Apply: the pair is set, the voice kerns the rest again, and the sheet
    // stays open to show which pairs moved, as the CLI names them.
    steps.push(Step::Press(ids::KERN_SET_APPLY));
    steps.push(Step::ExpectCli(
        &["kern", "get", "T", "o"],
        "/value",
        Value::from(-60.0),
    ));
    steps.push(Step::ExpectValue(ids::KERN_SET_REKERNED, line));
    steps.push(Step::ExpectPresent(ids::KERN_SET_KEEP_ONLY));
    // Keep only the pair: the new kerning is taken back, and the pair stays.
    steps.push(Step::Press(ids::KERN_SET_KEEP_ONLY));
    steps.push(Step::ExpectValue(
        ids::KERN_SET_REKERNED,
        ids::kern_set_kept_only_line("T", "o", would.len()),
    ));
    steps.push(Step::ExpectCli(
        &["kern", "list"],
        "/pairs",
        kept_only.clone(),
    ));
    steps.push(Step::ExpectCli(
        &["kern", "get", "T", "o"],
        "/by_hand",
        Value::from(true),
    ));
    steps.push(Step::Press(ids::KERN_SET_CANCEL));
    steps.push(Step::ExpectGone(ids::KERN_SET_SHEET));
    let scenario = Scenario {
        name: "kern_preview",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // What the sheet left is what `kern set --no-rekern` leaves: one hand pair,
    // with the table otherwise as `kern auto` made it, and one undo step takes
    // the pair back.
    assert_eq!(cli_ok(Some(&ds), &["kern", "list"])["pairs"], kept_only);
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(cli_ok(Some(&ds), &["kern", "list"])["pairs"], table);
}
