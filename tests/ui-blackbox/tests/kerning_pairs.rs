//! Blackbox UI test: Font > Kerning Pairs… lists the pairs that `kern list`
//! lists, with the ones set by hand marked. A search narrows the list by
//! glyph names or characters, Only Set by Hand keeps the hand pairs, and
//! Vertical lists the column pairs, as `kern list --vertical` does. The list
//! follows an agent's change to the kerning.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids::{self as ids, kerning_pairs};
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// The pairs that `kern list` replies, as the sheet keeps them.
fn listed(font: &Path) -> Vec<kerning_pairs::Pair> {
    cli_ok(Some(font), &["kern", "list"])["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| kerning_pairs::Pair {
            first: p["left"].as_str().unwrap().to_owned(),
            second: p["right"].as_str().unwrap().to_owned(),
            value: p["value"].as_f64().unwrap(),
            by_hand: p["by_hand"].as_bool().unwrap(),
            actor: p["actor"].as_str().map(str::to_owned),
            taught_by: p["taught_by"].as_str().map(str::to_owned),
            teaches: p["teaches"].as_bool().unwrap_or(false),
        })
        .collect()
}

/// The list's value for these pairs, out of `total`.
fn shown<'a>(pairs: impl IntoIterator<Item = &'a kerning_pairs::Pair>, total: usize) -> String {
    let lines: Vec<String> = pairs
        .into_iter()
        .take(kerning_pairs::LISTED)
        .map(kerning_pairs::line)
        .collect();
    kerning_pairs::value(&lines, total)
}

#[test]
fn kerning_pairs_are_listed_and_searched_as_kern_list_lists_them() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(Some(&ds), &["kern", "set", "A", "V", "-50"]);
    cli_ok(Some(&ds), &["kern", "auto"]);
    let pairs = listed(&ds);
    let total = pairs.len();
    assert!(total > kerning_pairs::LISTED, "{total} pairs");
    let hand: Vec<&kerning_pairs::Pair> = pairs.iter().filter(|p| p.by_hand).collect();
    let av: Vec<&kerning_pairs::Pair> = pairs
        .iter()
        .filter(|p| p.first == "A" && p.second == "V")
        .collect();
    assert_eq!(av.len(), 1, "A V is kerned");

    let mut steps = vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_KERNING_PAIRS),
        Step::ExpectPresent(ids::PAIRS_SHEET),
        Step::ExpectValue(
            ids::PAIRS_SUMMARY,
            kerning_pairs::summary(total, hand.len(), total, false),
        ),
        Step::ExpectValue(ids::PAIRS_TABLE, shown(&pairs, total)),
        // Two characters find the pair of their glyphs.
        Step::Set(ids::PAIRS_SEARCH, "AV".into()),
        Step::AwaitValue(ids::PAIRS_TABLE, shown(av.clone(), total)),
        Step::ExpectValue(
            ids::PAIRS_SUMMARY,
            kerning_pairs::summary(total, hand.len(), 1, true),
        ),
        Step::Set(ids::PAIRS_SEARCH, String::new()),
        Step::Press(ids::PAIRS_BY_HAND),
        Step::AwaitValue(ids::PAIRS_TABLE, shown(hand.clone(), total)),
    ];
    // An agent sets a pair by hand: the list follows.
    let mut after = hand.iter().map(|p| (*p).clone()).collect::<Vec<_>>();
    // An agent's pair waits apart from the voice for a person's mark.
    let agents = kerning_pairs::Pair {
        first: "T".into(),
        second: "o".into(),
        value: -77.0,
        by_hand: true,
        actor: Some("agent".into()),
        taught_by: None,
        teaches: false,
    };
    after.push(agents.clone());
    after.sort_by(|a, b| (&a.first, &a.second).cmp(&(&b.first, &b.second)));
    let row = after.iter().position(|p| p.first == "T").unwrap();
    // Marked good by the person in the app, it teaches the voice.
    let marked: Vec<kerning_pairs::Pair> = after
        .iter()
        .map(|p| {
            if p.first == "T" {
                kerning_pairs::Pair {
                    taught_by: Some("the person".into()),
                    teaches: true,
                    ..p.clone()
                }
            } else {
                p.clone()
            }
        })
        .collect();
    steps.extend([
        Step::Cli(&["--actor", "agent", "kern", "set", "T", "o", "-77"]),
        Step::AwaitValue(ids::PAIRS_TABLE, shown(&after, total)),
        Step::ExpectCli(
            &["kern", "list", "--search", "To"],
            "/pairs/0/teaches",
            json!(false),
        ),
        // Nothing is chosen, so nothing can be marked yet.
        Step::ExpectEnabled(ids::PAIRS_MARK_GOOD, false),
        Step::Press(Box::leak(ids::pair_row(row).into_boxed_str())),
        // The agent's pair has no good mark to take back.
        Step::ExpectEnabled(ids::PAIRS_CLEAR_MARK, false),
        Step::Press(ids::PAIRS_MARK_GOOD),
        Step::AwaitValue(ids::PAIRS_TABLE, shown(&marked, total)),
        Step::ExpectCli(
            &["kern", "list", "--search", "To"],
            "/pairs/0/teaches",
            json!(true),
        ),
        // The pair teaches already: only its mark can be taken back.
        Step::ExpectEnabled(ids::PAIRS_MARK_GOOD, false),
        Step::Press(ids::PAIRS_CLEAR_MARK),
        Step::AwaitValue(ids::PAIRS_TABLE, shown(&after, total)),
        Step::ExpectCli(
            &["kern", "list", "--search", "To"],
            "/pairs/0/teaches",
            json!(false),
        ),
        // The font kerns no column, as `kern list --vertical` says.
        Step::Press(ids::PAIRS_VERTICAL),
        Step::AwaitValue(ids::PAIRS_TABLE, kerning_pairs::value(&[], 0)),
        Step::ExpectCli(&["kern", "list", "--vertical"], "/pairs", json!([])),
        Step::Press(ids::PAIRS_CLOSE),
        Step::ExpectGone(ids::PAIRS_SHEET),
    ]);
    run(&Scenario {
        name: "kerning_pairs",
        font: Some(ds),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
}
