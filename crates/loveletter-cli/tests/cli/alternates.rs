//! CLI blackbox test: alternates.
//!
//! `glyph alternate` makes a glyph stand in for another under `salt`, a
//! named stylistic set, `init` or `fina`. The built font carries the GSUB
//! features, and the set's name goes into its name table. The shaper picks
//! the alternates once a feature is on. `layout` and `render text
//! --features` pick the same glyphs, and accented letters follow their base.
//!
//! This test sits below the UI layer because the accessibility tree does
//! not show the built font's tables or the shaper's choices.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::tables::layout::FeatureParams;
use read_fonts::types::NameId;
use read_fonts::{FontRef, TableProvider};
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn run(font: &Path, args: &[&str]) -> (bool, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.success(), v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(success && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path) -> PathBuf {
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Demo"])
        .output()
        .unwrap();
    assert!(out.status.success());
    dir.join("Demo.designspace")
}

/// A glyph drawn from one stroke, to stand in for another.
fn drawn(font: &Path, name: &str, skeleton: &str) {
    ok(font, &["glyph", "new", name, "--advance", "600"]);
    let strokes = format!(r#"[{{"id":"s","role":"stem","skeleton":"{skeleton}"}}]"#);
    ok(
        font,
        &["glyph", "set-skeleton", name, "--strokes", &strokes],
    );
}

fn names(glyphs: &Value) -> Vec<String> {
    glyphs
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

/// A font with `U.salt`, `F.ss01` ("Swash capitals"), `r.init` and
/// `e.fina`.
fn font_with_alternates(dir: &Path) -> PathBuf {
    let font = new_font(dir);
    ok(&font, &["glyph", "derive", "--all"]);
    drawn(
        &font,
        "U.salt",
        "M 60 700 C 90 500 90 300 90 260 C 90 100 510 100 510 260 L 510 700",
    );
    drawn(&font, "F.ss01", "M 100 0 L 100 700 L 560 760");
    drawn(&font, "r.init", "M 20 300 L 120 500 L 120 0");
    drawn(
        &font,
        "e.fina",
        "M 100 250 L 400 250 C 400 400 100 400 100 250 C 100 100 300 0 580 200",
    );
    let salt = ok(
        &font,
        &[
            "glyph",
            "alternate",
            "U.salt",
            "--of",
            "U",
            "--feature",
            "salt",
        ],
    );
    // Accented letters built on U get alternates built on U.salt.
    let accented: Vec<&str> = salt["alternate"]["accented"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(accented.contains(&"Uacute.salt"), "{salt}");
    ok(
        &font,
        &[
            "glyph",
            "alternate",
            "F.ss01",
            "--of",
            "F",
            "--feature",
            "ss01",
            "--name",
            "Swash capitals",
        ],
    );
    ok(
        &font,
        &[
            "glyph",
            "alternate",
            "r.init",
            "--of",
            "r",
            "--feature",
            "init",
        ],
    );
    ok(
        &font,
        &[
            "glyph",
            "alternate",
            "e.fina",
            "--of",
            "e",
            "--feature",
            "fina",
        ],
    );
    font
}

#[test]
fn built_font_carries_the_alternates_and_the_shaper_picks_them() {
    let dir = tempfile::tempdir().unwrap();
    let font = font_with_alternates(&dir.path().join("f"));
    let ttf = dir.path().join("demo.ttf");
    ok(&font, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let bytes = std::fs::read(&ttf).unwrap();
    let built = FontRef::new(&bytes).unwrap();
    let gsub = built.gsub().unwrap();
    let features = gsub.feature_list().unwrap();
    let mut tags = Vec::new();
    let mut set_name = None;
    for record in features.feature_records() {
        let tag = record.feature_tag().to_string();
        let feature = record.feature(features.offset_data()).unwrap();
        if tag == "ss01"
            && let Some(Ok(FeatureParams::StylisticSet(params))) = feature.feature_params()
        {
            set_name = Some(params.ui_name_id());
        }
        tags.push(tag);
    }
    for tag in ["aalt", "salt", "ss01", "init", "fina"] {
        assert!(tags.iter().any(|t| t == tag), "{tag} missing from {tags:?}");
    }
    // The set's name is in the name table, where apps read it for their menus.
    let name_id: NameId = set_name.expect("ss01 carries its name");
    let name_table = built.name().unwrap();
    let names_found: Vec<String> = name_table
        .name_record()
        .iter()
        .filter(|r| r.name_id() == name_id)
        .filter_map(|r| r.string(name_table.string_data()).ok())
        .map(|s| s.chars().collect())
        .collect();
    assert!(
        names_found.iter().any(|n| n == "Swash capitals"),
        "{names_found:?}"
    );
    let text = "UFÚ rare err";
    let shaped = |features: &str| {
        let v = ok(&font, &["shape", text, "--features", features]);
        names(&v["glyphs"])
    };
    let laid = |features: &str| {
        let v = ok(&font, &["layout", text, "--features", features]);
        names(&v["glyphs"])
    };
    // Off by default: the text engine sets the plain letters.
    assert_eq!(
        shaped(""),
        [
            "U", "F", "Uacute", "space", "r", "a", "r", "e", "space", "e", "r", "r"
        ]
    );
    assert_eq!(shaped("salt")[..3], ["U.salt", "F", "Uacute.salt"]);
    assert_eq!(shaped("ss01")[..3], ["U", "F.ss01", "Uacute"]);
    // init and fina only at a word's edges: `rare` starts and ends with
    // them, `err` has neither an initial r nor a final e.
    assert_eq!(
        shaped("init,fina")[3..],
        [
            "space", "r.init", "a", "r", "e.fina", "space", "e", "r", "r"
        ]
    );
    // The layout picks what the shaper picks.
    for features in [
        "",
        "salt",
        "ss01",
        "init",
        "fina",
        "init,fina",
        "salt,ss01,init,fina",
    ] {
        assert_eq!(laid(features), shaped(features), "--features {features}");
    }
    // `render text` lays the line out the same way.
    let png = dir.path().join("line.png");
    let on = ok(
        &font,
        &[
            "render",
            "text",
            text,
            "--out",
            png.to_str().unwrap(),
            "--features",
            "salt,init",
        ],
    );
    let off = ok(
        &font,
        &["render", "text", text, "--out", png.to_str().unwrap()],
    );
    assert_ne!(on["layout_sha"], off["layout_sha"]);
}

#[test]
fn features_list_and_remove_take_the_accented_alternates_along() {
    let dir = tempfile::tempdir().unwrap();
    let font = font_with_alternates(&dir.path().join("f"));
    let listed = ok(&font, &["font", "features"]);
    let tags: Vec<&str> = listed["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["tag"].as_str().unwrap())
        .collect();
    assert_eq!(tags, ["salt", "ss01", "init", "fina"]);
    let ss01 = &listed["features"][1];
    assert_eq!(ss01["name"], "Swash capitals");
    assert_eq!(ss01["named"], true);
    assert_eq!(listed["features"][2]["applies"], "word_start");
    let shown = ok(&font, &["glyph", "show", "Uacute.salt"])["glyph"].clone();
    assert_eq!(shown["alternate"]["of"], "Uacute");
    assert_eq!(shown["alternate"]["feature"], "salt");
    assert!(shown["unicodes"].as_array().unwrap().is_empty());

    let removed = ok(&font, &["glyph", "alternate", "U.salt", "--remove"]);
    assert!(
        removed["alternate"]["removed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n == "Uacute.salt"),
        "{removed}"
    );
    let (found, _) = run(&font, &["glyph", "show", "Uacute.salt"]);
    assert!(!found);
    assert!(ok(&font, &["glyph", "show", "U.salt"])["glyph"]["alternate"].is_null());
    // One undo brings the alternate and its accented letters back.
    let history = ok(&font, &["history", "--limit", "1"]);
    let id = history["entries"][0]["id"].as_u64().unwrap().to_string();
    ok(&font, &["undo", "--id", &id]);
    assert_eq!(
        ok(&font, &["glyph", "show", "Uacute.salt"])["glyph"]["alternate"]["of"],
        "Uacute"
    );
}

#[test]
fn alternate_errors_say_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let font = font_with_alternates(&dir.path().join("f"));
    for (args, words) in [
        (
            vec!["glyph", "alternate", "F", "--of", "F", "--feature", "salt"],
            "itself",
        ),
        (
            vec![
                "glyph",
                "alternate",
                "U.salt",
                "--of",
                "U",
                "--feature",
                "ss21",
            ],
            "ss01 to ss20",
        ),
        (
            vec![
                "glyph",
                "alternate",
                "e.fina",
                "--of",
                "r",
                "--feature",
                "init",
            ],
            "stylistic set",
        ),
        (
            vec![
                "glyph",
                "alternate",
                "e.fina",
                "--of",
                "e",
                "--feature",
                "fina",
                "--name",
                "Tails",
            ],
            "stylistic set",
        ),
        (vec!["glyph", "alternate", "a", "--remove"], "font features"),
        (vec!["layout", "x", "--features", "liga"], "font features"),
    ] {
        let (success, v) = run(&font, &args);
        assert!(!success, "{args:?}: {v}");
        let said = format!("{} {}", v["error"]["message"], v["error"]["hint"]);
        assert!(said.contains(words), "{args:?}: {said}");
    }
}

#[test]
fn script_proportions_draw_a_small_x_height_under_tall_capitals() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path().join("s"))
        .args([
            "--family",
            "Demo",
            "--template",
            "latin-basic",
            "--proportions",
            "script",
        ])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(out.status.success(), "{v}");
    let metrics = &v["result"]["metrics"];
    assert_eq!(metrics["x_height"], 350.0);
    assert_eq!(metrics["cap_height"], 720.0);
    let font = dir.path().join("s").join("Demo.designspace");
    // The letters were moved onto the new lines, so the top of x is near 350.
    let laid = ok(&font, &["layout", "xH"]);
    let x_top = laid["glyphs"][0]["bbox"][3].as_f64().unwrap();
    assert!((x_top - 350.0).abs() < 60.0, "{laid}");
    // By default the font keeps the template's own lines.
    let plain = loveletter()
        .args(["font", "new"])
        .arg(dir.path().join("p"))
        .args(["--family", "Demo"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&plain.stdout).unwrap();
    assert_eq!(v["result"]["metrics"]["x_height"], 500.0);
}

/// A font with Latin and Cyrillic letters accepted, and the standard
/// features made from them.
fn font_with_standard_features(dir: &Path) -> (PathBuf, Value) {
    let font = new_font(dir);
    ok(&font, &["font", "add-template", "cyrillic-basic"]);
    ok(&font, &["glyph", "derive", "--all"]);
    let added = ok(
        &font,
        &[
            "font",
            "features",
            "add",
            "zero,frac,sups,subs,ordn,pnum,smcp,c2sc,locl",
        ],
    );
    (font, added)
}

#[test]
fn standard_features_are_made_from_the_font_and_picked_by_the_shaper() {
    let dir = tempfile::tempdir().unwrap();
    let (font, added) = font_with_standard_features(&dir.path().join("f"));
    let made = |tag: &str| {
        added["added"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["feature"] == tag)
            .map(|a| a["made"].as_array().unwrap().len())
            .unwrap_or(0)
    };
    for tag in [
        "zero", "numr", "dnom", "sups", "subs", "smcp", "c2sc", "locl", "pnum",
    ] {
        assert!(made(tag) > 0, "{tag}: {added}");
    }
    // ª is built on `a` but has no capital, so it has no small capital. One
    // that was built on `a.sc` ran past its advance.
    assert!(
        !run(&font, &["glyph", "show", "ordfeminine.sc"]).0,
        "{added}"
    );
    let ttf = dir.path().join("demo.ttf");
    ok(&font, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let bytes = std::fs::read(&ttf).unwrap();
    let built = FontRef::new(&bytes).unwrap();
    let gsub = built.gsub().unwrap();
    let features = gsub.feature_list().unwrap();
    let tags: Vec<String> = features
        .feature_records()
        .iter()
        .map(|r| r.feature_tag().to_string())
        .collect();
    for tag in [
        "aalt", "zero", "frac", "numr", "dnom", "sups", "subs", "ordn", "pnum", "smcp", "c2sc",
        "locl",
    ] {
        assert!(tags.iter().any(|t| t == tag), "{tag} missing from {tags:?}");
    }
    let shaped = |text: &str, features: &str, language: Option<&str>| {
        let mut args = vec!["shape", text, "--features", features];
        if let Some(language) = language {
            args.extend(["--language", language]);
        }
        let v = ok(&font, &args);
        names(&v["glyphs"])
    };
    let laid = |text: &str, features: &str, language: Option<&str>| {
        let mut args = vec!["layout", text, "--features", features];
        if let Some(language) = language {
            args.extend(["--language", language]);
        }
        names(&ok(&font, &args)["glyphs"])
    };
    for (text, features, language, want) in [
        ("10", "zero", None, vec!["one", "zero.zero"]),
        (
            "1/2",
            "frac",
            None,
            vec!["one.numr", "fraction", "two.dnom"],
        ),
        // Only figures that touch the slash take part in a fraction.
        (
            "1st H2O 10 1/2 3/4",
            "frac",
            None,
            vec![
                "one",
                "s",
                "t",
                "space",
                "H",
                "two",
                "O",
                "space",
                "one",
                "zero",
                "space",
                "one.numr",
                "fraction",
                "two.dnom",
                "space",
                "three.numr",
                "fraction",
                "four.dnom",
            ],
        ),
        (
            "and/or 24/365",
            "frac",
            None,
            vec![
                "a",
                "n",
                "d",
                "slash",
                "o",
                "r",
                "space",
                "two.numr",
                "four.numr",
                "fraction",
                "three.dnom",
                "six.dnom",
                "five.dnom",
            ],
        ),
        ("x2", "sups", None, vec!["x.sups", "two.sups"]),
        ("H2O", "subs", None, vec!["H", "two.subs", "O"]),
        ("1st", "ordn", None, vec!["one", "s.sups", "t.sups"]),
        (
            "101",
            "pnum",
            None,
            vec!["one.pnum", "zero.pnum", "one.pnum"],
        ),
        ("Aa", "smcp", None, vec!["A", "a.sc"]),
        ("Éé", "smcp,c2sc", None, vec!["Eacute.c2sc", "eacute.sc"]),
        // The Turkish i keeps out of the fi ligature.
        ("fi", "", Some("TRK"), vec!["f", "i.loclTRK"]),
        ("fi", "", None, vec!["f_i"]),
        ("ки", "", Some("BGR"), vec!["ka-cy.loclBGR", "i-cy"]),
    ] {
        assert_eq!(shaped(text, features, language), want, "{text} {features}");
        assert_eq!(
            laid(text, features, language),
            want,
            "{text} {features} layout"
        );
    }
    // Small capitals keep the lowercase's colour: their stems are the
    // lowercase's within a tenth.
    let stem = |glyph: &str| {
        ok(&font, &["glyph", "measure", glyph])["vertical_stems"][0]
            .as_f64()
            .unwrap()
    };
    for (lower, small) in [("n", "h.sc"), ("l", "i.sc"), ("n", "n.sc")] {
        let (a, b) = (stem(lower), stem(small));
        assert!(
            (a - b).abs() <= 0.1 * a,
            "{small} stem {b} against {lower} {a}"
        );
    }
    // Making a feature again draws its forms again, as one undo step.
    let again = ok(&font, &["font", "features", "add", "zero"]);
    assert_eq!(again["added"][0]["redrawn"][0], "zero.zero");
    // For a feature that is drawn by hand, the command refuses and the hint
    // explains why.
    let (success, v) = run(&font, &["font", "features", "add", "swsh"]);
    assert!(!success);
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("glyph alternate"),
        "{v}"
    );
}

fn new_font_from(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

#[test]
fn a_script_face_sets_word_ends_by_default_and_joins_its_alternates() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font_from(&dir.path().join("f"), "latin-cursive");
    ok(&font, &["glyph", "derive", "--all"]);
    ok(&font, &["glyph", "new", "e.fina", "--advance", "470"]);
    let strokes = r#"[{"id":"entry","role":"hairline","skeleton":"M0,21 C96,101 199,135 225,238"},{"id":"body","role":"bowl","skeleton":"M225,238 C235,278 218,331 160,331 C74,331 80,249 72,189 C63,118 63,18 165,18 C260,18 360,40 420,130 C455,185 440,250 395,250"}]"#;
    ok(
        &font,
        &["glyph", "set-skeleton", "e.fina", "--strokes", strokes],
    );
    ok(
        &font,
        &[
            "glyph",
            "alternate",
            "e.fina",
            "--of",
            "e",
            "--feature",
            "fina",
        ],
    );
    // The alternate joins the way its letter does, so it has its own joined
    // forms.
    let listed = ok(&font, &["glyph", "list"]);
    let forms: Vec<&str> = listed["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|g| g["name"].as_str())
        .filter(|n| n.starts_with("e.fina.join"))
        .collect();
    assert!(!forms.is_empty(), "{listed}");
    // With no feature named, the word's last e takes its final form, joined
    // to the letter before it; the first e of `here` stays plain.
    let shaped = names(&ok(&font, &["shape", "here"])["glyphs"]);
    let laid = names(&ok(&font, &["layout", "here"])["glyphs"]);
    assert_eq!(shaped, laid);
    assert!(shaped[3].starts_with("e.fina.join_in"), "{shaped:?}");
    assert!(!shaped[1].starts_with("e.fina"), "{shaped:?}");
}

#[test]
fn alternates_kern_as_their_base_unless_they_have_pairs_of_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let font = font_with_alternates(&dir.path().join("f"));
    ok(&font, &["kern", "set", "F", "o", "-50"]);
    let kern_of = |features: &str| {
        ok(&font, &["layout", "Fo", "--features", features])["glyphs"][1]["kern"]
            .as_f64()
            .unwrap()
    };
    let shaped_advance = |features: &str| {
        ok(&font, &["shape", "Fo", "--features", features])["glyphs"][0]["x_advance"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(kern_of(""), -50.0);
    assert_eq!(kern_of("ss01"), -50.0);
    let f = ok(&font, &["glyph", "show", "F.ss01"])["glyph"]["advance"]
        .as_f64()
        .unwrap();
    assert_eq!(shaped_advance("ss01"), (f - 50.0) as i64);
    ok(&font, &["kern", "set", "F.ss01", "o", "-10"]);
    assert_eq!(kern_of("ss01"), -10.0);
    assert_eq!(shaped_advance("ss01"), (f - 10.0) as i64);
}

#[test]
fn slashed_zero_takes_the_figure_width_and_small_caps_keep_their_parts() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(&dir.path().join("f"));
    ok(&font, &["glyph", "derive", "--all"]);
    // Make the figures proportional, so that tabular ones can be made.
    ok(&font, &["glyph", "set-advance", "one", "--advance", "400"]);
    ok(&font, &["font", "features", "add", "zero,tnum,smcp"]);
    for command in ["shape", "layout"] {
        let set = names(&ok(&font, &[command, "10", "--features", "zero,tnum"])["glyphs"]);
        assert_eq!(set, ["one.tnum", "zero.zero.tnum"], "{command}");
    }
    let tabular = ok(&font, &["glyph", "show", "zero.zero.tnum"])["glyph"].clone();
    let one = ok(&font, &["glyph", "show", "one.tnum"])["glyph"].clone();
    assert_eq!(tabular["advance"], one["advance"]);
    // A small capital of a letter built from parts is built from the
    // parts' small capitals, so it changes when the pen changes.
    let d = ok(&font, &["glyph", "show", "dcroat.sc"])["glyph"].clone();
    assert_eq!(d["baked"], false, "{d}");
    assert!(
        d["components"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["base"] == "d.sc"),
        "{d}"
    );
}

// The CLI reports a glyph's ink box, not whether an end is cut level, and
// the blackbox UI cannot read an outline, so the CLI layer owns this check.
#[test]
fn a_small_capital_is_drawn_to_its_own_height() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(&dir.path().join("f"));
    ok(&font, &["glyph", "derive", "--all"]);
    ok(&font, &["font", "add-style", "Bold"]);
    ok(&font, &["font", "features", "add", "smcp,c2sc"]);
    // The template's x-height is 500 and its cap height 700; a small capital
    // rises 8% of the way between them.
    let height = 516.0;
    let top = |style: &[&str], glyph: &str| {
        let mut args = style.to_vec();
        args.extend(["glyph", "measure", glyph]);
        let bbox = ok(&font, &args)["bbox"].clone();
        (bbox[1].as_f64().unwrap(), bbox[3].as_f64().unwrap())
    };
    for style in [&[][..], &["--in-style", "Bold"][..]] {
        // A stem is cut level on the small capital's height, as a capital's is
        // on the cap height, and the bowl beside it is kept flush with the cut.
        // Left round, the stem bulged half a pen over the bowl.
        for glyph in ["b.sc", "e.sc", "B.c2sc"] {
            let (low, high) = top(style, glyph);
            assert!(
                (high - height).abs() <= 2.0 && low >= -2.0,
                "{style:?} {glyph} spans {low}..{high}, not 0..{height}"
            );
        }
        // A round letter overshoots its line by as much as its capital does, no more:
        // the drawing is fitted for the pen's growth, not scaled under it.
        let (_, small) = top(style, "o.sc");
        let (_, capital) = top(style, "O");
        assert!(
            small - height <= capital - 700.0 + 2.0,
            "{style:?} o.sc reaches {small} over {height}; O reaches {capital} over 700"
        );
    }
}

#[test]
fn alternates_and_made_features_reach_the_family_s_other_styles() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(&dir.path().join("f"));
    ok(&font, &["glyph", "derive", "--all"]);
    ok(&font, &["font", "add-style", "Bold"]);
    drawn(
        &font,
        "U.salt",
        "M 60 700 C 90 500 90 300 90 260 C 90 100 510 100 510 260 L 510 700",
    );
    ok(
        &font,
        &[
            "glyph",
            "alternate",
            "U.salt",
            "--of",
            "U",
            "--feature",
            "salt",
        ],
    );
    ok(&font, &["font", "features", "add", "smcp"]);
    let bold = |glyph: &str| {
        let (found, v) = run(&font, &["--in-style", "Bold", "glyph", "show", glyph]);
        assert!(found, "{glyph} in Bold: {v}");
        v["result"]["glyph"].clone()
    };
    assert_eq!(bold("U.salt")["alternate"]["of"], "U");
    assert_eq!(bold("Uacute.salt")["alternate"]["of"], "Uacute");
    assert_eq!(bold("a.sc")["alternate"]["feature"], "smcp");
    // It is drawn with the Bold's own pen, so it is heavier than the Regular's.
    let stem = |style: &[&str]| {
        let mut args = style.to_vec();
        args.extend(["glyph", "measure", "h.sc"]);
        ok(&font, &args)["vertical_stems"][0].as_f64().unwrap()
    };
    assert!(stem(&["--in-style", "Bold"]) > stem(&[]) + 10.0);
}
