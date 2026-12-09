//! CLI blackbox test: `font set-classification` takes a class or a category
//! in any of its spellings (spaces, hyphens, underscores, capitals), names
//! the nearest one when it refuses a word, and `font info` gives back every
//! class and category that `schema` lists, by the same name.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use serde_json::Value;

fn run(font: &Path, args: &[&str]) -> Value {
    let out = assert_cmd::Command::cargo_bin("loveletter")
        .unwrap()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

#[test]
fn classification_spellings_fold_and_a_miss_names_the_nearest() {
    let (_dir, ds) = crate::fixtures::font(&["--family", "Classed"], &[]);
    let classification = |ds: &Path| ok(ds, &["font", "info"])["classification"].clone();
    for spelling in [
        "neo-grotesque",
        "Neo Grotesque",
        "neo_grotesque",
        "NeoGrotesque",
    ] {
        ok(&ds, &["font", "set-classification", "--class", spelling]);
        assert_eq!(classification(&ds)["class"], "neo_grotesque", "{spelling}");
    }
    ok(
        &ds,
        &["font", "set-classification", "--category", "Sans-Serif"],
    );
    assert_eq!(classification(&ds)["category"], "sans_serif");

    let refused = run(
        &ds,
        &["font", "set-classification", "--class", "neo-grotesk"],
    );
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(
        refused["error"]["hint"], "Did you mean `neo_grotesque`?",
        "{refused}"
    );

    // Every name that `schema` lists comes back from `font info` as it was
    // written.
    let schema = ok(&ds, &["schema"]).to_string();
    let names_of = |kind: &str| -> Vec<String> {
        let at = schema.find(&format!("\"{kind}\":")).unwrap();
        let tail = &schema[at..];
        let list = &tail[tail.find("\"enum\":[").unwrap() + 8..];
        let list = &list[..list.find(']').unwrap()];
        list.split(',')
            .map(|n| n.trim_matches('"').to_owned())
            .collect()
    };
    for (kind, flag, field) in [
        ("VoxClass", "--class", "class"),
        ("Category", "--category", "category"),
    ] {
        let names = names_of(kind);
        assert!(names.len() > 3, "{kind}: {names:?}");
        for name in names {
            ok(&ds, &["font", "set-classification", flag, &name]);
            assert_eq!(classification(&ds)[field], name.as_str(), "{kind}");
        }
    }
}
