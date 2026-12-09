//! CLI blackbox tests: `font balance` sets each Han character in its em cell
//! as a shipping typeface does. It centres the character's face, pulls it a
//! quarter of the way against its centre of gravity, and keeps it inside the
//! band. It also scales a face whose size differs from the set's. All of this
//! is one undo step, and a second run changes nothing. `font review` names a
//! face that is off its place (`off_centre`), with the command to fix it. A
//! balanced cjk-basic set has no such face and no more cracks than before.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn run(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Han", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

/// How many findings of each code the review makes.
fn codes(review: &Value) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for g in review["glyphs"].as_array().unwrap() {
        for f in g["findings"].as_array().unwrap() {
            *out.entry(f["code"].as_str().unwrap().to_owned())
                .or_default() += 1;
        }
    }
    out
}

/// The x of every number pair in a skeleton path.
fn xs(path: &str) -> Vec<f64> {
    let nums: Vec<f64> = path
        .split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-'))
        .filter_map(|t| t.parse().ok())
        .collect();
    nums.chunks(2).map(|p| p[0]).collect()
}

#[test]
fn a_character_drawn_to_one_side_is_set_in_the_middle_of_its_cell() {
    let (_dir, ds) = new_font("latin-basic");
    // Square ends at a pen of 80, whatever the template sets, so that the
    // test measures the box below at the size that it was drawn for.
    ok(
        &ds,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":80,"contrast":0.1}"#,
            "--rules",
            r#"{"terminal_default":{"kind":"butt"},"stem_scale":1.0,"hairline_ratio":1.0,"overshoot":10.0,"join_thinning":0.15}"#,
        ],
    );
    // 口 drawn as a box against the left of its cell, and 品's part.
    ok(
        &ds,
        &[
            "glyph",
            "new",
            "uni53E3",
            "--unicode",
            "U+53E3",
            "--advance",
            "1000",
        ],
    );
    let boxed = json!([
        { "id": "shu1", "role": "shu", "skeleton": "M 100 650 L 100 0" },
        { "id": "zhe1", "role": "zhe", "skeleton": "M 100 650 L 560 650 L 560 0" },
        { "id": "heng1", "role": "heng", "skeleton": "M 100 40 L 560 40" }
    ]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "uni53E3",
            "--strokes",
            &boxed.to_string(),
        ],
    );
    let review = ok(&ds, &["glyph", "review", "uni53E3"]);
    let off: Vec<&Value> = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == "off_centre")
        .collect();
    assert_eq!(off.len(), 1, "{review}");
    assert!(
        off[0]["fix"]
            .as_str()
            .unwrap()
            .starts_with("font balance uni53E3"),
        "{review}"
    );

    // Named by its character, the glyph moves right toward the middle of its
    // cell. Its strokes move with its face, and it ends where it belongs.
    let balanced = ok(&ds, &["font", "balance", "口"]);
    let row = &balanced["balanced"][0];
    assert_eq!(row["glyph"], "uni53E3", "{balanced}");
    let moved = row["moved"][0].as_f64().unwrap();
    assert!(moved > 100.0, "{balanced}");
    assert_eq!(row["scaled"], json!([1.0, 1.0]), "{balanced}");
    for axis in 0..2 {
        assert!(
            row["off_after"][axis].as_f64().unwrap().abs() < 1.0,
            "{balanced}"
        );
    }
    assert_eq!(balanced["off_centre_before"], 1, "{balanced}");
    assert_eq!(balanced["off_centre_after"], 0, "{balanced}");
    let shown = ok(&ds, &["glyph", "show", "uni53E3"]);
    let stroke = &shown["glyph"]["strokes"][0];
    assert_eq!(
        xs(stroke["skeleton"].as_str().unwrap())[0],
        100.0 + moved,
        "{shown}"
    );
    let review = ok(&ds, &["glyph", "review", "uni53E3"]);
    assert!(
        !review["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "off_centre"),
        "{review}"
    );
    // Settled: a second run changes nothing.
    let again = ok(&ds, &["font", "balance", "口"]);
    assert_eq!(again["reply"], "unchanged", "{again}");

    // A part that other characters are built from stays where it is drawn.
    ok(
        &ds,
        &[
            "glyph",
            "new",
            "uni54C1",
            "--unicode",
            "U+54C1",
            "--advance",
            "1000",
        ],
    );
    ok(
        &ds,
        &[
            "glyph",
            "set-components",
            "uni54C1",
            "--components",
            &json!([{ "base": "uni53E3", "transform": [0.5, 0, 0, 0.5, 250, 400] }]).to_string(),
        ],
    );
    // A part is never moved, so its place in 品 does not shift. For a boxy
    // part, balance checks only the scale. A box drawn this small (口) needs
    // no scaling, so nothing changes.
    let drawn = ok(&ds, &["glyph", "show", "uni53E3"])["glyph"]["strokes"].clone();
    let named = ok(&ds, &["--dry-run", "font", "balance", "uni53E3"]);
    assert!(named["balanced"].as_array().unwrap().is_empty(), "{named}");
    assert!(
        !named["left"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["glyph"] == "uni53E3"),
        "{named}"
    );
    assert_eq!(
        ok(&ds, &["glyph", "show", "uni53E3"])["glyph"]["strokes"],
        drawn,
        "a part is never moved"
    );

    // The command refuses a character that is not an ideograph, and gives the
    // next step.
    let refused = run(&ds, &["font", "balance", "a"]);
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(
        refused["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("Han character"),
        "{refused}"
    );
}

#[test]
fn a_balanced_han_set_has_no_face_off_its_place_and_no_more_cracks() {
    let (_dir, ds) = new_font("cjk-basic");
    let before = codes(&ok(&ds, &["font", "review"]));
    assert!(
        before.get("off_centre").copied().unwrap_or(0) > 50,
        "{before:?}"
    );

    let balanced = ok(&ds, &["font", "balance"]);
    assert!(
        balanced["balanced"].as_array().unwrap().len() > 300,
        "{}",
        balanced["balanced"].as_array().unwrap().len()
    );
    assert_eq!(
        balanced["off_centre_after"], 0,
        "{}",
        balanced["off_centre_after"]
    );
    assert!(
        balanced["face_off_after"].as_u64().unwrap()
            <= balanced["face_off_before"].as_u64().unwrap(),
        "faces scaled to the set's: {} → {}",
        balanced["face_off_before"],
        balanced["face_off_after"]
    );
    // The radicals, top forms and parts keep their places, each with the reason.
    assert!(
        balanced["left"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["why"].is_string())
    );

    let after = codes(&ok(&ds, &["font", "review"]));
    assert_eq!(after.get("off_centre"), None, "{after:?}");
    // Scaling never brings two parts within a crack of each other. Balance
    // only moves a face that would crowd, and names it as held.
    for code in ["self_crowding", "stroke_pokes_through", "outline_sliver"] {
        assert!(
            after.get(code).copied().unwrap_or(0) <= before.get(code).copied().unwrap_or(0),
            "{code}: {before:?} → {after:?}"
        );
    }
    let again = ok(&ds, &["--dry-run", "font", "balance"]);
    assert!(again["balanced"].as_array().unwrap().is_empty(), "{again}");

    // One undo step takes the whole balance back.
    let id = ok(&ds, &["history", "--limit", "1"])["entries"][0]["id"].to_string();
    ok(&ds, &["undo", "--id", &id]);
    let undone = codes(&ok(&ds, &["font", "review"]));
    assert_eq!(undone, before);
}

#[test]
fn a_boxy_character_is_drawn_smaller_than_an_open_face_of_the_same_size() {
    // Ten open crosses make a set to measure one character against. 口 (a
    // closed box) and 山 (open at the top) have the same face size.
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Han"])
        .assert()
        .success();
    let ds = dir.path().join("Han.designspace");
    for i in 0..10u32 {
        let code = 0x4E00 + i;
        let name = format!("uni{code:04X}");
        ok(
            &ds,
            &[
                "glyph",
                "new",
                &name,
                "--unicode",
                &format!("U+{code:04X}"),
                "--advance",
                "1000",
            ],
        );
        ok(
            &ds,
            &[
                "glyph",
                "set-skeleton",
                &name,
                "--strokes",
                &json!([
                    { "id": "shu", "role": "shu", "skeleton": "M 500 885 L 500 115" },
                    { "id": "heng", "role": "heng", "skeleton": "M 115 500 L 885 500" }
                ])
                .to_string(),
            ],
        );
    }
    let boxed = json!([
        { "id": "shu1", "role": "shu", "skeleton": "M 90 910 L 90 90" },
        { "id": "heng1", "role": "heng", "skeleton": "M 90 910 L 910 910" },
        { "id": "shu2", "role": "shu", "skeleton": "M 910 910 L 910 90" },
        { "id": "heng2", "role": "heng", "skeleton": "M 90 90 L 910 90" }
    ]);
    let open = json!([
        { "id": "shu1", "role": "shu", "skeleton": "M 90 910 L 90 90" },
        { "id": "shu2", "role": "shu", "skeleton": "M 500 910 L 500 90" },
        { "id": "shu3", "role": "shu", "skeleton": "M 910 910 L 910 90" },
        { "id": "heng1", "role": "heng", "skeleton": "M 90 90 L 910 90" }
    ]);
    for (name, hex, strokes) in [("uni53E3", "53E3", &boxed), ("uni5C71", "5C71", &open)] {
        ok(
            &ds,
            &[
                "glyph",
                "new",
                name,
                "--unicode",
                &format!("U+{hex}"),
                "--advance",
                "1000",
            ],
        );
        ok(
            &ds,
            &[
                "glyph",
                "set-skeleton",
                name,
                "--strokes",
                &strokes.to_string(),
            ],
        );
    }
    ok(&ds, &["glyph", "derive", "--all"]);

    let balanced = ok(&ds, &["font", "balance", "口", "山"]);
    let rows: BTreeMap<String, Value> = balanced["balanced"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| (b["glyph"].as_str().unwrap().to_owned(), b.clone()))
        .collect();
    let kou = rows
        .get("uni53E3")
        .unwrap_or_else(|| panic!("口 is scaled smaller: {balanced}"));
    assert!(kou["scaled"][0].as_f64().unwrap() < 1.0, "{kou}");
    assert!(kou["scaled"][1].as_f64().unwrap() < 1.0, "{kou}");
    assert!(
        kou["face_after"][0].as_f64().unwrap() < kou["face_before"][0].as_f64().unwrap(),
        "{kou}"
    );
    assert!(
        kou["face_after"][1].as_f64().unwrap() < kou["face_before"][1].as_f64().unwrap(),
        "{kou}"
    );
    // The open face of the same size is not scaled.
    assert_eq!(rows["uni5C71"]["scaled"], json!([1.0, 1.0]), "{balanced}");
    // Settled: a second run changes nothing.
    let again = ok(&ds, &["--dry-run", "font", "balance", "口", "山"]);
    assert!(again["balanced"].as_array().unwrap().is_empty(), "{again}");
}

#[test]
fn font_balance_opens_a_crowded_centre_and_a_second_run_changes_nothing() {
    let (_dir, ds) = new_font("cjk-basic");
    // 实 is drawn with a roof part and strokes crowded in the middle. The
    // review names it `inner_space`, with the balance command.
    let review = ok(&ds, &["font", "review"]);
    let mut named = None;
    for g in review["glyphs"].as_array().unwrap() {
        if g["glyph"] != "uni5B9F" {
            continue;
        }
        for f in g["findings"].as_array().unwrap() {
            if f["code"] == "inner_space" {
                named = Some(f.clone());
            }
        }
    }
    let f = named.unwrap_or_else(|| panic!("实 is named `inner_space`: {review}"));
    assert_eq!(f["severity"], "low", "{f}");
    assert!(
        f["fix"]
            .as_str()
            .unwrap()
            .starts_with("font balance uni5B9F"),
        "{f}"
    );
    let before = ok(&ds, &["glyph", "measure", "uni5B9F"])["han"]["inner_space"]
        .as_f64()
        .unwrap();
    let balanced = ok(&ds, &["font", "balance", "uni5B9F"]);
    assert_eq!(balanced["balanced"][0]["glyph"], "uni5B9F", "{balanced}");
    let after = ok(&ds, &["glyph", "measure", "uni5B9F"])["han"]["inner_space"]
        .as_f64()
        .unwrap();
    assert!(after > before, "中宫 opens: {before} -> {after}");
    // Settled: a second run changes nothing, and the review is quiet.
    let again = ok(&ds, &["--dry-run", "font", "balance", "uni5B9F"]);
    assert!(again["balanced"].as_array().unwrap().is_empty(), "{again}");
    let review = ok(&ds, &["glyph", "review", "uni5B9F"]);
    assert!(
        !review["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "inner_space"),
        "{review}"
    );
}

#[test]
fn font_balance_and_font_even_settle_together_with_no_new_cracks() {
    let (_dir, ds) = new_font("cjk-basic");
    let before = codes(&ok(&ds, &["font", "review"]));
    assert!(
        before.get("off_centre").copied().unwrap_or(0) > 50,
        "{before:?}"
    );

    let balanced = ok(&ds, &["font", "balance"]);
    assert!(
        balanced["balanced"].as_array().unwrap().len() > 300,
        "{}",
        balanced["balanced"].as_array().unwrap().len()
    );
    ok(&ds, &["font", "even"]);

    let after = codes(&ok(&ds, &["font", "review"]));
    assert_eq!(after.get("off_centre"), None, "{after:?}");
    assert_eq!(after.get("inner_space"), None, "{after:?}");
    // The boxy scaling, the spacing and the pen widths that `font even` sets
    // leave no new crack.
    for code in [
        "self_crowding",
        "stroke_pokes_through",
        "outline_sliver",
        "outline_step",
    ] {
        assert!(
            after.get(code).copied().unwrap_or(0) <= before.get(code).copied().unwrap_or(0),
            "{code}: {before:?} -> {after:?}"
        );
    }
    // Both settle together: a second run of either changes nothing.
    let again_b = ok(&ds, &["--dry-run", "font", "balance"]);
    assert!(
        again_b["balanced"].as_array().unwrap().is_empty(),
        "{again_b}"
    );
    let again_e = ok(&ds, &["--dry-run", "font", "even"]);
    assert!(
        again_e["evened"].as_array().unwrap().is_empty(),
        "{again_e}"
    );
}
