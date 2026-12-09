//! CLI blackbox test: `kern list` counts every pair (`total`) and the ones
//! set by hand (`by_hand`), and `--search` and `--by-hand` narrow `pairs`
//! by the rule that the apps' Kerning Pairs sheet uses. A search names a
//! glyph by its name or its character, or one pair by two of them.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use serde_json::{Value, json};

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = assert_cmd::Command::cargo_bin("loveletter")
        .unwrap()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

/// The pairs that a search lists, as `left right` lines.
fn found(font: &Path, args: &[&str]) -> Vec<String> {
    let mut all = vec!["kern", "list"];
    all.extend_from_slice(args);
    ok(font, &all)["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            format!(
                "{} {}",
                p["left"].as_str().unwrap(),
                p["right"].as_str().unwrap()
            )
        })
        .collect()
}

#[test]
fn kern_list_counts_the_pairs_and_a_search_narrows_them() {
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Listed", "--template", "latin-basic"],
        &[&["glyph", "derive", "A", "V", "T", "o", "Aacute"]],
    );
    ok(&ds, &["kern", "set", "A", "V", "-50"]);
    ok(&ds, &["kern", "set", "T", "o", "-30"]);
    ok(&ds, &["kern", "set", "Aacute", "V", "-40"]);
    let all = ok(&ds, &["kern", "list"]);
    assert_eq!(all["total"], 3, "{all}");
    assert_eq!(all["by_hand"], 3, "{all}");
    assert_eq!(all["pairs"].as_array().unwrap().len(), 3, "{all}");

    // Two characters, with or without a space, name one pair.
    assert_eq!(found(&ds, &["--search", "AV"]), ["A V"]);
    assert_eq!(found(&ds, &["--search", "A V"]), ["A V"]);
    // One glyph lists its pairs on either side, by name or by character.
    assert_eq!(found(&ds, &["--search", "V"]), ["A V", "Aacute V"]);
    assert_eq!(found(&ds, &["--search", "Á"]), ["Aacute V"]);
    assert_eq!(found(&ds, &["--search", "Aacute"]), ["Aacute V"]);
    assert!(found(&ds, &["--search", "x"]).is_empty());
    // The counts stay those of the whole font.
    let searched = ok(&ds, &["kern", "list", "--search", "AV"]);
    assert_eq!(searched["total"], 3, "{searched}");

    // A pair that the measure kerned is not set by hand.
    ok(&ds, &["kern", "auto"]);
    let auto = ok(&ds, &["kern", "list"]);
    assert_eq!(auto["by_hand"], 3, "{auto}");
    assert!(auto["total"].as_u64().unwrap() >= 3, "{auto}");
    let hand = found(&ds, &["--by-hand"]);
    assert_eq!(hand, ["A V", "Aacute V", "T o"]);
    // A pair set by hand says who set it and whether the voice learns from
    // it. An agent's pair waits apart until the person marks it good.
    ok(&ds, &["--actor", "agent", "kern", "set", "T", "o", "-20"]);
    let agents = &ok(&ds, &["kern", "list", "--search", "To"])["pairs"][0];
    assert_eq!(agents["actor"], "agent", "{agents}");
    assert_eq!(agents["teaches"], false, "{agents}");
    ok(&ds, &["kern", "mark", "T", "o", "good"]);
    let marked = &ok(&ds, &["kern", "list", "--search", "To"])["pairs"][0];
    assert_eq!(marked["teaches"], true, "{marked}");
    assert_eq!(marked["taught_by"], "cli", "{marked}");
    let own = &ok(&ds, &["kern", "list", "--search", "AV"])["pairs"][0];
    assert_eq!(own["actor"], "cli", "{own}");
    assert_eq!(own["teaches"], true, "{own}");
    // A column has its own pairs.
    let column = ok(&ds, &["kern", "list", "--vertical", "--search", "AV"]);
    assert_eq!(column["pairs"], json!([]), "{column}");
    assert_eq!(column["total"], 0, "{column}");
}
