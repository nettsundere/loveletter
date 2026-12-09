//! CLI blackbox test: a glyph whose own strokes draw one of its parts again
//! comes out heavier, as a blob. `glyph set-components` and `glyph
//! set-skeleton` name such a part in their reply, with the commands that
//! keep one drawing, and `glyph review` reports it (`drawn_twice`). A part
//! beside strokes of the glyph's own, as `l` in `ł`, is not drawn twice.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use serde_json::Value;

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = assert_cmd::Command::cargo_bin("loveletter")
        .unwrap()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

fn drawn_twice_in_review(font: &Path, glyph: &str) -> Vec<Value> {
    ok(font, &["glyph", "review", glyph])["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == "drawn_twice")
        .cloned()
        .collect()
}

#[test]
fn a_part_that_the_strokes_draw_again_is_named() {
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Twice", "--template", "latin-basic"],
        &[&["glyph", "derive", "o", "c", "l", "lslash"]],
    );
    // `o` keeps its stroke and takes `c` as a part as well: the stroke
    // covers all of the part's ink.
    let set = ok(
        &ds,
        &[
            "glyph",
            "set-components",
            "o",
            "--components",
            r#"[{"base":"c","transform":[1,0,0,1,0,0]}]"#,
        ],
    );
    assert_eq!(set["drawn_twice"][0]["part"], "c", "{set}");
    assert!(
        set["drawn_twice"][0]["covered"].as_f64().unwrap() >= 0.6,
        "{set}"
    );
    let warning = set["warning"].as_str().unwrap();
    assert!(
        warning.contains("glyph set-components o --components none"),
        "{warning}"
    );
    let found = drawn_twice_in_review(&ds, "o");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["fix"], "glyph set-components o --components none");

    // The fix leaves one drawing, and nothing is said.
    let fixed = ok(
        &ds,
        &["glyph", "set-components", "o", "--components", "none"],
    );
    assert!(fixed.get("drawn_twice").is_none(), "{fixed}");
    assert!(drawn_twice_in_review(&ds, "o").is_empty());

    // `ł` is its part `l` and a slash of its own: not drawn twice.
    assert!(drawn_twice_in_review(&ds, "lslash").is_empty());
}
