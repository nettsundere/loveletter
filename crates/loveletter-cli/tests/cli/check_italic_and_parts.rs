//! CLI blackbox tests: what `check` and `font review` measure ink against.
//!
//! - An italic is measured upright, in the frame that its letters were
//!   drawn in. A slanted top that crosses the advance, or an accent placed
//!   along the slant, belongs to the italic and is not a fault.
//! - A part (a tail that several letters place) takes the room of the
//!   letters that place it, so its own zero advance is not a fault either.
//! - A new font from any built-in template, with every letter accepted,
//!   passes `check` with nothing to report.
//! - So does its Bold, although the heavier pen could carry a descender's
//!   tail past the line.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(&["--family", "Demo", "--template", template], &[])
}

/// [`new_font`] with every placeholder derived.
fn derived_font(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

/// `(glyph, code)` of every problem that `check` reports.
fn problems(font: &Path) -> Vec<(String, String)> {
    ok(font, &["check"])["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["glyph"].as_str().unwrap().to_owned(),
                p["code"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn review_codes(font: &Path, glyph: &str) -> Vec<String> {
    ok(font, &["glyph", "review", glyph])["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap().to_owned())
        .collect()
}

fn set_t(font: &Path, bar: &str) {
    let strokes = format!(
        r#"[{{"id":"bar","role":"crossbar","skeleton":"{bar}"}},{{"id":"stem","role":"stem","skeleton":"M 300 700 L 300 0"}}]"#
    );
    ok(font, &["glyph", "set-skeleton", "T", "--strokes", &strokes]);
    ok(font, &["glyph", "set-advance", "T", "--advance", "600"]);
}

#[test]
fn an_italics_slanted_top_crossing_its_advance_is_no_fault() {
    let (_dir, ds) = new_font("latin-basic");
    // Upright, this bar sits inside its advance. Leaned 12°, its right end
    // crosses the advance by more than the pen width, as Helvetica Oblique's
    // T does.
    set_t(&ds, "M 20 700 L 580 700");
    ok(&ds, &["font", "set-metrics", "--italic-angle", "-12"]);
    let flagged = |ds: &Path| {
        problems(ds)
            .into_iter()
            .any(|(g, c)| g == "T" && c == "outline_outside_advance")
    };
    assert!(!flagged(&ds), "{:?}", problems(&ds));
    // A bar that is too wide for its advance when upright is still too wide
    // in the italic.
    set_t(&ds, "M -100 700 L 700 700");
    assert!(flagged(&ds), "{:?}", problems(&ds));
}

#[test]
fn an_italics_accents_and_dots_are_judged_along_the_slant() {
    let (_dir, ds) = derived_font("latin-basic");
    ok(&ds, &["font", "set-metrics", "--italic-angle", "-12"]);
    // The acute sits over the top of e along the slant, and the dot of ?
    // sits under its hook. Measured upright, both are centred.
    assert!(
        !review_codes(&ds, "eacute").contains(&"mark_off_centre".to_owned()),
        "{:?}",
        review_codes(&ds, "eacute")
    );
    assert!(
        !review_codes(&ds, "question").contains(&"punctuation_dot_off_axis".to_owned()),
        "{:?}",
        review_codes(&ds, "question")
    );
    assert_eq!(problems(&ds), vec![]);
}

#[test]
fn a_part_takes_the_room_of_the_letters_that_place_it() {
    let (_dir, ds) = new_font("latin-basic");
    ok(&ds, &["glyph", "derive", "n"]);
    ok(&ds, &["glyph", "derive", "h"]);
    // A descender tail drawn once, centred on its origin, with no advance.
    ok(&ds, &["glyph", "new", "_tail", "--advance", "0"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "_tail",
            "--strokes",
            r#"[{"id":"tail","role":"stem","skeleton":"M 0 0 L 0 -150 L -60 -150"}]"#,
        ],
    );
    for letter in ["n", "h"] {
        let components = r#"[{"base":"_tail","transform":[1,0,0,1,400,0]}]"#;
        ok(
            &ds,
            &[
                "glyph",
                "set-components",
                letter,
                "--components",
                components,
            ],
        );
    }
    let tail: Vec<_> = problems(&ds)
        .into_iter()
        .filter(|(g, _)| g == "_tail")
        .collect();
    assert_eq!(tail, vec![], "a placed part is no fault");
    assert!(
        !review_codes(&ds, "_tail").contains(&"sidebearings_off_family".to_owned()),
        "a part has no spacing of its own"
    );

    // Once no letter places the tail, it is a glyph of its own again. It
    // then has no room and no code point, and `check` reports both.
    for letter in ["n", "h"] {
        ok(
            &ds,
            &["glyph", "set-components", letter, "--components", "[]"],
        );
    }
    let codes: Vec<String> = problems(&ds)
        .into_iter()
        .filter(|(g, _)| g == "_tail")
        .map(|(_, c)| c)
        .collect();
    assert!(codes.contains(&"zero_advance".to_owned()), "{codes:?}");
    assert!(codes.contains(&"no_unicode".to_owned()), "{codes:?}");
}

#[test]
fn a_defined_mark_is_a_part_from_the_start() {
    // This is the README's own example, in a monospace font where every
    // other glyph has the same cell width.
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Code", "--monospace", "600"])
        .assert()
        .success();
    let ds = dir.path().join("Code.designspace");
    ok(&ds, &["glyph", "derive", "i"]);
    ok(
        &ds,
        &[
            "font",
            "mark",
            "set",
            "drop",
            "--shape",
            r#"{"kind":"drop","r":40,"apex":2.2}"#,
        ],
    );
    assert_eq!(problems(&ds), vec![], "defined, not yet placed");
    ok(
        &ds,
        &["glyph", "place-mark", "i", "drop", "--at", "250,620"],
    );
    assert_eq!(problems(&ds), vec![], "placed");
}

/// Every letter of a built-in template is accepted as it is drawn. The font
/// that a person starts from leaves nothing for `check` to report.
fn template_is_check_clean(template: &str) {
    let (_dir, ds) = derived_font(template);
    assert_eq!(problems(&ds), vec![], "{template}");
}

#[test]
fn latin_and_cyrillic_templates_are_check_clean() {
    for t in ["latin-basic", "cyrillic-basic", "greek-basic"] {
        template_is_check_clean(t);
    }
}

#[test]
fn joined_templates_are_check_clean() {
    for t in ["latin-cursive", "cyrillic-cursive"] {
        template_is_check_clean(t);
    }
}

#[test]
fn east_asian_templates_are_check_clean() {
    for t in ["cjk-basic", "kana-basic", "hangul-basic"] {
        template_is_check_clean(t);
    }
}

#[test]
fn other_scripts_templates_are_check_clean() {
    for t in [
        "arabic-basic",
        "devanagari-basic",
        "thai-basic",
        "lao-basic",
        "emoji-basic",
    ] {
        template_is_check_clean(t);
    }
}

#[test]
fn a_glyph_a_feature_reaches_needs_no_code_point_and_an_orphan_does() {
    let (_dir, ds) = new_font("latin-basic");
    ok(&ds, &["glyph", "derive", "a"]);
    let single_storey = r#"[{"id":"bowl","role":"bowl","skeleton":"M 400 250 C 400 400 330 480 240 480 C 150 480 90 400 90 250 C 90 100 150 20 240 20 C 330 20 400 100 400 250 Z"},{"id":"stem","role":"stem","skeleton":"M 400 480 L 400 0"}]"#;
    for name in ["a.ss01", "a.ss02", "orphan"] {
        ok(&ds, &["glyph", "new", name, "--advance", "500"]);
        ok(
            &ds,
            &["glyph", "set-skeleton", name, "--strokes", single_storey],
        );
    }
    // The alternates are reached through `ss01` and `ss02`, as the build
    // writes them.
    ok(
        &ds,
        &[
            "glyph",
            "alternate",
            "a.ss01",
            "--of",
            "a",
            "--feature",
            "ss01",
        ],
    );
    ok(
        &ds,
        &[
            "glyph",
            "alternate",
            "a.ss02",
            "--of",
            "a",
            "--feature",
            "ss02",
        ],
    );
    let unreached: Vec<String> = problems(&ds)
        .into_iter()
        .filter(|(_, c)| c == "no_unicode")
        .map(|(g, _)| g)
        .collect();
    // Only a glyph with no code point, no feature and no letter that places
    // it is unreachable. That is a real orphan.
    assert_eq!(unreached, vec!["orphan".to_owned()]);
}

#[test]
fn a_kana_voicing_mark_takes_no_room_of_its_own() {
    let (_dir, ds) = derived_font("kana-basic");
    // U+3099 and U+309A combine with the kana before them.
    for mark in ["uni3099", "uni309A"] {
        assert!(
            !review_codes(&ds, mark).contains(&"advance_off_em".to_owned()),
            "{mark}: {:?}",
            review_codes(&ds, mark)
        );
    }
}

#[test]
fn a_monospace_font_composes_no_ligature_wider_than_its_cell() {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Code", "--monospace", "600"])
        .assert()
        .success();
    let ds = dir.path().join("Code.designspace");
    ok(&ds, &["glyph", "derive", "--all"]);
    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["font", "add-ligatures", "--compose", "f"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(!out.status.success(), "{v}");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("font add-code-ligatures"),
        "{v}"
    );
    // The template's own ligatures stand in one cell, and the font stays
    // check-clean.
    assert_eq!(problems(&ds), vec![]);
}

#[test]
fn a_swash_flourish_may_pass_the_lines_a_letter_may_not() {
    let (_dir, ds) = new_font("latin-basic");
    ok(&ds, &["glyph", "derive", "G"]);
    // A tail that hangs well below the descender of -250.
    let tail = r#"[{"id":"bowl","role":"bowl","skeleton":"M 500 600 C 400 720 100 720 100 350 C 100 0 400 0 500 300 L 500 -330 C 500 -400 300 -400 200 -350"}]"#;
    ok(&ds, &["glyph", "new", "G.swsh", "--advance", "600"]);
    ok(&ds, &["glyph", "set-skeleton", "G.swsh", "--strokes", tail]);
    ok(
        &ds,
        &[
            "glyph",
            "alternate",
            "G.swsh",
            "--of",
            "G",
            "--feature",
            "swsh",
        ],
    );
    let below = |ds: &Path, glyph: &str| {
        problems(ds)
            .into_iter()
            .any(|(g, c)| g == glyph && c == "outline_below_descender")
    };
    assert!(!below(&ds, "G.swsh"), "{:?}", problems(&ds));
    // The same drawing on the letter itself goes past the line and is
    // reported.
    ok(&ds, &["glyph", "set-skeleton", "G", "--strokes", tail]);
    assert!(below(&ds, "G"), "{:?}", problems(&ds));
}

#[test]
fn a_bold_keeps_its_tails_inside_the_lines() {
    let (_dir, ds) = derived_font("latin-basic");
    let lowest = |style: &str, glyph: &str| {
        ok(&ds, &["--in-style", style, "glyph", "measure", glyph])["bbox"][1]
            .as_f64()
            .unwrap()
    };
    let regular_j = lowest("Regular", "j");
    ok(&ds, &["font", "add-style", "Bold"]);
    let bold: Vec<(String, String)> = ok(&ds, &["--in-style", "Bold", "check"])["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["glyph"].as_str().unwrap().to_owned(),
                p["code"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    for glyph in ["g", "j", "eng", "brokenbar"] {
        assert!(
            !bold
                .iter()
                .any(|(g, c)| g == glyph && c == "outline_below_descender"),
            "{bold:?}"
        );
    }
    // The tail dips past the line by the style's overshoot, as in the
    // Regular, and not further.
    assert!(
        (lowest("Bold", "j") - regular_j).abs() <= 2.0,
        "{regular_j}"
    );
}

/// An italic leans the scripts that have italics and leaves a Han
/// character upright. 中 keeps its upright outline while T leans. A part
/// named for a Han character (`uni4E2D.left`) stays upright as well. The
/// test stays in the CLI layer because it asserts the outline numbers.
#[test]
fn an_italic_leans_latin_and_leaves_han_upright() {
    let (_dir, ds) = new_font("latin-basic");
    set_t(&ds, "M 20 700 L 580 700");
    let zhong = r#"[{"id":"box","role":"shu","skeleton":"M 200 600 L 200 200 L 800 200 L 800 600 Z"},{"id":"stem","role":"shu","skeleton":"M 500 800 L 500 -50"}]"#;
    for name in ["uni4E2D", "uni4E2D.left"] {
        let unicode: &[&str] = if name == "uni4E2D" {
            &["--unicode", "U+4E2D"]
        } else {
            &[]
        };
        let mut args = vec!["glyph", "new", name, "--advance", "1000"];
        args.extend_from_slice(unicode);
        ok(&ds, &args);
        ok(&ds, &["glyph", "set-skeleton", name, "--strokes", zhong]);
    }
    let outline =
        |ds: &Path, name: &str| ok(ds, &["glyph", "show", name])["glyph"]["outline"].clone();
    let (han, part, t) = (
        outline(&ds, "uni4E2D"),
        outline(&ds, "uni4E2D.left"),
        outline(&ds, "T"),
    );
    ok(&ds, &["font", "set-metrics", "--italic-angle", "-12"]);
    assert_eq!(outline(&ds, "uni4E2D"), han, "中 stands upright");
    assert_eq!(outline(&ds, "uni4E2D.left"), part, "its part too");
    assert_ne!(outline(&ds, "T"), t, "T leans");
    assert!(
        !problems(&ds).iter().any(|(g, _)| g.starts_with("uni4E2D")),
        "{:?}",
        problems(&ds)
    );
}
