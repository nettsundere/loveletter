//! CLI blackbox tests for the style rule that narrows strokes where they
//! crowd. These tests sit below the UI layer, because the narrowing shows
//! only in the outline points of a few glyphs. The apps' checkbox sets the
//! same rule, and the UI scenario checks that the checkbox exists.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use kurbo::{BezPath, Point, Shape};
use serde_json::{Value, json};

fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"))
        .path()
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = Command::cargo_bin("loveletter")
        .expect("binary built by cargo test")
        .env("LOVELETTER_CONFIG_DIR", config_dir())
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).expect("one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

/// A Latin font with every glyph drawn, and a Bold style added to it.
fn family() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[
            &["glyph", "derive", "--all"],
            &["font", "add-style", "Bold"],
        ],
    )
}

fn bold(ds: &Path, args: &[&str]) -> Value {
    let mut all = vec!["--in-style", "Bold"];
    all.extend_from_slice(args);
    ok(ds, &all)
}

fn rules(ds: &Path) -> Value {
    bold(ds, &["font", "info"])["style"]["rules"].clone()
}

fn outline(ds: &Path, glyph: &str) -> Value {
    bold(ds, &["glyph", "show", glyph])["glyph"]["outline"].clone()
}

#[test]
fn a_heavier_style_narrows_its_strokes_only_where_they_crowd() {
    let (_dir, ds) = family();
    // The Regular keeps its strokes as drawn: its skeletons were drawn for
    // its own pen.
    let regular = ok(&ds, &["font", "info"])["style"]["rules"].clone();
    assert!(regular.get("narrow_where_crowded").is_none(), "{regular}");
    // The Bold's pen is heavier than the pen that the skeletons were drawn
    // for, so adding it turned the narrowing on.
    let on = rules(&ds);
    assert_eq!(on["narrow_where_crowded"], json!(true), "{on}");
    let narrowed = (rounded(&outline(&ds, "percent")), outline(&ds, "o"));
    let problems_narrowed = bold(&ds, &["check"])["problems"].clone();
    // A fresh Latin family with a Bold has nothing for `check` to report.
    assert_eq!(problems_narrowed, json!([]), "{problems_narrowed}");

    let mut off = on.clone();
    off.as_object_mut().unwrap().remove("narrow_where_crowded");
    bold(&ds, &["font", "set-style", "--rules", &off.to_string()]);
    // The slash of % runs close beside its two rings at the Bold pen, so
    // they narrowed there. The o has nothing beside it and keeps the same
    // outline either way.
    assert_ne!(rounded(&outline(&ds, "percent")), narrowed.0);
    assert_eq!(outline(&ds, "o"), narrowed.1);
    // The narrowing adds no problem that `check` finds. It may clear one: the
    // three strokes of ∭ overlap at the whole Bold pen, and drawn apart they
    // stay inside the advance.
    let problems_off = bold(&ds, &["check"])["problems"].clone();
    for problem in problems_narrowed.as_array().unwrap() {
        assert!(
            problems_off.as_array().unwrap().contains(problem),
            "{problem} comes with the narrowing"
        );
    }

    // Turning the rule off is one undo step, and the undo brings the narrowed
    // outline back. The undo draws it again, and the two drawings agree to a
    // millionth of a unit, not to the last digit, so they compare rounded.
    let latest = bold(&ds, &["history"])["entries"][0]["id"].to_string();
    bold(&ds, &["undo", "--id", &latest]);
    assert_eq!(rules(&ds)["narrow_where_crowded"], json!(true));
    assert_eq!(rounded(&outline(&ds, "percent")), narrowed.0);
}

/// The outline's paths with every number rounded to a hundredth of a unit.
fn rounded(outline: &Value) -> Vec<String> {
    outline
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let path = c["path"].as_str().unwrap();
            let mut out = String::new();
            let mut number = String::new();
            for ch in path.chars().chain(std::iter::once(' ')) {
                if ch.is_ascii_digit() || ch == '.' || (ch == '-' && number.is_empty()) {
                    number.push(ch);
                    continue;
                }
                if !number.is_empty() {
                    let v: f64 = number.parse().unwrap();
                    out.push_str(&format!("{:.2}", v));
                    number.clear();
                }
                out.push(ch);
            }
            out
        })
        .collect()
}

/// A glyph in the Bold with these strokes, each given as `(id, skeleton)`.
fn draw(ds: &Path, glyph: &str, strokes: &[(&str, String)]) {
    let strokes: Vec<Value> = strokes
        .iter()
        .map(|(id, skeleton)| json!({"id": id, "skeleton": skeleton}))
        .collect();
    let strokes = Value::Array(strokes).to_string();
    bold(ds, &["glyph", "set-skeleton", glyph, "--strokes", &strokes]);
}

/// The Bold's rules without the narrowing.
fn narrowing_off(ds: &Path) {
    let mut off = rules(ds);
    off.as_object_mut().unwrap().remove("narrow_where_crowded");
    bold(ds, &["font", "set-style", "--rules", &off.to_string()]);
}

/// Each stroke's narrowest width, as `glyph measure` gives it, by stroke id.
fn widths(ds: &Path, glyph: &str) -> std::collections::BTreeMap<String, Value> {
    bold(ds, &["glyph", "measure", glyph])["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| (w["stroke"].as_str().unwrap().to_owned(), w.clone()))
        .collect()
}

fn fraction(w: &Value) -> f64 {
    w["fraction"].as_f64().unwrap()
}

#[test]
fn a_stroke_narrows_only_beside_the_stroke_that_crowds_it() {
    let (_dir, ds) = family();
    bold(&ds, &["glyph", "new", "crowd"]);
    // A stem, and a short stroke beside it, a fifth of the pen of white apart
    // at the whole Bold pen.
    draw(&ds, "crowd", &[("stem", "M 300 100 L 300 700".into())]);
    let pen = widths(&ds, "crowd")["stem"]["full"].as_f64().unwrap();
    let beside = 300.0 + pen * 1.2;
    draw(
        &ds,
        "crowd",
        &[
            ("stem", "M 300 100 L 300 700".into()),
            ("short", format!("M {beside} 330 L {beside} 470")),
        ],
    );
    let narrowed = outline(&ds, "crowd");
    // Just inside the stem's right edge: white beside the short stroke, where
    // the stem narrows, and ink far above it, where the stem keeps its pen.
    let edge = 300.0 + pen / 2.0 - 3.0;
    assert!(!inked(&narrowed, Point::new(edge, 400.0)), "{narrowed}");
    assert!(inked(&narrowed, Point::new(edge, 650.0)), "{narrowed}");
    // It narrows no further than 0.75 of the pen, and the review has nothing
    // to say about it.
    let stem = &widths(&ds, "crowd")["stem"];
    assert!((0.74..0.95).contains(&fraction(stem)), "{stem}");
    let review = bold(&ds, &["glyph", "review", "crowd"])["findings"].clone();
    assert!(!review.to_string().contains("stroke_thinned"), "{review}");

    narrowing_off(&ds);
    assert!(inked(&outline(&ds, "crowd"), Point::new(edge, 400.0)));
}

#[test]
fn a_stroke_that_runs_into_another_joins_it_at_the_whole_pen() {
    let (_dir, ds) = family();
    bold(&ds, &["glyph", "new", "ear"]);
    // The ear of 阝 runs down into its stem: the white between them narrows
    // until their ink meets. That is a join, not a crowd, so neither stroke
    // narrows, and the drawing is the same with the rule off.
    draw(
        &ds,
        "ear",
        &[
            ("stem", "M 300 100 L 300 700".into()),
            ("ear", "M 500 700 L 360 250".into()),
        ],
    );
    let joined = outline(&ds, "ear");
    for (stroke, width) in widths(&ds, "ear") {
        assert!(fraction(&width) > 0.95, "{stroke}: {width}");
    }
    narrowing_off(&ds);
    assert_eq!(outline(&ds, "ear"), joined);
}

#[test]
fn an_end_that_meets_a_narrowed_stroke_stays_flush_with_it() {
    let (_dir, ds) = family();
    bold(&ds, &["glyph", "new", "bars"]);
    draw(&ds, "bars", &[("low", "M 100 400 L 900 400".into())]);
    let thick = height(&outline(&ds, "bars"));
    let pen = widths(&ds, "bars")["low"]["full"].as_f64().unwrap();
    let edge = 400.0 - thick / 2.0;
    // Two level bars with too little white between them, and a stem whose top
    // end stops on the lower bar's edge. The bars narrow, but the lower bar
    // keeps its pen where the stem meets it, so no crack opens above the stem.
    draw(
        &ds,
        "bars",
        &[
            ("low", "M 100 400 L 900 400".into()),
            (
                "high",
                format!(
                    "M 100 {} L 900 {}",
                    400.0 + thick * 1.1,
                    400.0 + thick * 1.1
                ),
            ),
            ("stem", format!("M 600 {edge} L 600 100")),
        ],
    );
    let narrowed = outline(&ds, "bars");
    let just_inside = edge + 2.0;
    assert!(
        inked(&narrowed, Point::new(600.0, just_inside)),
        "{narrowed}"
    );
    assert!(
        !inked(&narrowed, Point::new(250.0, just_inside)),
        "{narrowed}"
    );
    for (stroke, width) in widths(&ds, "bars") {
        assert!(fraction(&width) >= 0.74, "{stroke}: {width} (pen {pen})");
    }

    narrowing_off(&ds);
    assert!(inked(&outline(&ds, "bars"), Point::new(250.0, just_inside)));
}

/// Three level bars on a stem, as in 車, the skeletons of the bars `apart` times a bar's
/// drawn thickness apart, and that thickness. The stem stands at x 300, and the bars run
/// on to x 900, far past it.
fn bars_on_a_stem(ds: &Path, apart: f64) -> f64 {
    let bar = |y: f64| format!("M 100 {y} L 900 {y}");
    bold(ds, &["glyph", "new", "bars"]);
    draw(ds, "bars", &[("low", bar(200.0))]);
    let thick = height(&outline(ds, "bars"));
    let gap = (thick * apart).round();
    draw(
        ds,
        "bars",
        &[
            ("low", bar(200.0)),
            ("middle", bar(200.0 + gap)),
            ("high", bar(200.0 + 2.0 * gap)),
            ("stem", format!("M 300 {} L 300 120", 280.0 + 2.0 * gap)),
        ],
    );
    thick
}

#[test]
fn strokes_that_meet_across_an_angle_open_no_crack() {
    // The narrowing turned on in cjk-basic's Regular. 以's tick crosses its
    // stem, the legs of 巫's two 人 arrive at its stem, and 命's roof runs down
    // over 卩. The skeletons and the pen's reach missed the ink of their caps
    // and corners, and the narrowing opened a crack beside each. Read from the
    // ink that each stroke draws, these meetings stay joined.
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    let mut on = ok(&ds, &["font", "info"])["style"]["rules"].clone();
    on["narrow_where_crowded"] = json!(true);
    ok(&ds, &["font", "set-style", "--rules", &on.to_string()]);
    for glyph in ["uni4EE5", "uni5DEB", "uni547D"] {
        let findings = ok(&ds, &["glyph", "review", glyph])["findings"].clone();
        assert!(
            !findings.to_string().contains("self_crowding"),
            "{glyph}: {findings}"
        );
    }
}

#[test]
fn bars_that_only_the_heavier_pen_closes_open_again() {
    let (_dir, ds) = family();
    // The bars stand 0.9 of their thickness apart, as the bars of 隹 do when 灌
    // squeezes it small: the skeletons were drawn for the Regular's lighter pen,
    // and only the Bold's pen makes their ink overlap. Far from the stem, the
    // bars narrow, as far as 0.75 of the pen, and a white opens between them
    // again. Beside the stem, whose ends land on the outer bars, those bars keep
    // their pen, so the white there stays closed instead of opening into a crack.
    let thick = bars_on_a_stem(&ds, 0.9);
    let gap = (thick * 0.9).round();
    let between = Point::new(800.0, 200.0 + gap / 2.0);
    let by_the_stem = Point::new(330.0, 200.0 + gap / 2.0);
    let narrowed = outline(&ds, "bars");
    assert!(!inked(&narrowed, between), "{narrowed}");
    assert!(inked(&narrowed, by_the_stem), "{narrowed}");
    for (stroke, width) in widths(&ds, "bars") {
        assert!(fraction(&width) >= 0.74, "{stroke}: {width}");
    }
    narrowing_off(&ds);
    assert!(inked(&outline(&ds, "bars"), between));
}

#[test]
fn bars_too_close_to_open_keep_the_whole_pen() {
    let (_dir, ds) = family();
    // The bars stand 0.8 of their thickness apart. Opened as far as 0.75 of the
    // pen allows, the white would be a crack, so the bars stay merged at the
    // whole pen, and no stroke is drawn lighter than the rest of the glyph.
    // The layout, not the pen, has to give such a part room.
    bars_on_a_stem(&ds, 0.8);
    let merged = outline(&ds, "bars");
    for (stroke, width) in widths(&ds, "bars") {
        assert!(fraction(&width) > 0.95, "{stroke}: {width}");
    }
    narrowing_off(&ds);
    assert_eq!(outline(&ds, "bars"), merged);
}

#[test]
fn a_white_too_small_to_read_is_filled_and_the_review_names_it() {
    let (_dir, ds) = family();
    // A small box of four strokes, drawn in the Regular and so in the Bold too.
    // The Bold pen closes its counter to a speck, 10 units across. Its sides end
    // in its corners, so no narrowing can open it. A heavier style fills the
    // speck, and the review finds no sliver of white. With the rule off, the
    // speck stays.
    bold(&ds, &["glyph", "new", "probe"]);
    draw(&ds, "probe", &[("bar", "M 100 400 L 600 400".into())]);
    let level = height(&outline(&ds, "probe"));
    draw(&ds, "probe", &[("stem", "M 400 100 L 400 600".into())]);
    let upright = width(&outline(&ds, "probe"));
    let (low, high) = (300.0, 300.0 + level + 10.0);
    let (left, right) = (300.0, 300.0 + upright + 10.0);
    let sides = json!([
        {"id": "top", "skeleton": format!("M {left} {high} L {right} {high}")},
        {"id": "right", "skeleton": format!("M {right} {high} L {right} {low}")},
        {"id": "bottom", "skeleton": format!("M {right} {low} L {left} {low}")},
        {"id": "left", "skeleton": format!("M {left} {low} L {left} {high}")},
    ]);
    ok(&ds, &["glyph", "new", "box"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "box",
            "--strokes",
            &sides.to_string(),
        ],
    );
    let middle = Point::new((left + right) / 2.0, (low + high) / 2.0);
    assert!(inked(&outline(&ds, "box"), middle));
    let review = bold(&ds, &["glyph", "review", "box"])["findings"].clone();
    assert!(!review.to_string().contains("sliver of white"), "{review}");
    // The Regular's lighter pen keeps the counter open, so the review of the
    // family names the white that the Bold closes, and its fix sets the glyphs
    // in both styles.
    let regular = ok(&ds, &["glyph", "show", "box"])["glyph"]["outline"].clone();
    assert!(!inked(&regular, middle), "{regular}");
    let closed = || -> Value {
        let family = ok(&ds, &["font", "review"])["family"].clone();
        family
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["code"] == "whites_closed")
            .cloned()
            .unwrap_or_else(|| panic!("whites_closed in {family}"))
    };
    let found = closed();
    assert_eq!(found["heavier"], "Bold", "{found}");
    assert_eq!(found["lighter"], "Regular", "{found}");
    assert_eq!(found["severity"], "low", "{found}");
    let glyphs = found["glyphs"].as_array().unwrap();
    assert!(
        glyphs.contains(&json!({"glyph": "box", "heavier": 0, "lighter": 1})),
        "{found}"
    );
    // The white is closed whether or not the speck is filled.
    narrowing_off(&ds);
    assert!(!inked(&outline(&ds, "box"), middle));
    let glyphs = closed()["glyphs"].clone();
    assert!(
        glyphs
            .as_array()
            .unwrap()
            .contains(&json!({"glyph": "box", "heavier": 0, "lighter": 1})),
        "{glyphs}"
    );
}

#[test]
fn the_review_names_a_stroke_drawn_below_three_quarters_of_its_pen() {
    let (_dir, ds) = family();
    // In the Regular, which does not narrow: a stem with square ends, whose
    // two corners on one side are moved in by hand, so the stem is drawn at
    // about 0.6 of its pen all along.
    ok(&ds, &["glyph", "new", "upright"]);
    let stem = json!([{
        "id": "stem",
        "skeleton": "M 300 150 L 300 600",
        "start": {"kind": "butt"},
        "end": {"kind": "butt"},
    }]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "upright",
            "--strokes",
            &stem.to_string(),
        ],
    );
    let full = ok(&ds, &["glyph", "measure", "upright"])["strokes"][0].clone();
    assert!(fraction(&full) > 0.95, "{full}");
    // The stem runs up, so its left edge faces -x, and the move goes toward
    // its middle.
    let by = format!("{},0", 0.4 * full["full"].as_f64().unwrap());
    for at in ["stem@0:left", "stem@1:left"] {
        ok(
            &ds,
            &[
                "glyph", "override", "add", "upright", "--at", at, "--by", &by,
            ],
        );
    }
    let thin = ok(&ds, &["glyph", "measure", "upright"])["strokes"][0].clone();
    assert!((0.5..0.7).contains(&fraction(&thin)), "{thin}");
    assert!(thin["thin_for"].as_f64().unwrap() > 0.0, "{thin}");
    let findings = ok(&ds, &["glyph", "review", "upright"])["findings"].clone();
    let named: Vec<&Value> = findings
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == "stroke_thinned")
        .collect();
    let [finding] = named[..] else {
        panic!("one stroke_thinned in {findings}");
    };
    let message = finding["message"].as_str().unwrap();
    assert!(message.contains("`stem`"), "{finding}");
    assert_eq!(finding["fix"], "glyph override clear upright", "{finding}");

    // Drawn as its strokes draw it again, the stem is whole, and the review
    // says nothing more.
    ok(&ds, &["glyph", "override", "clear", "upright"]);
    let findings = ok(&ds, &["glyph", "review", "upright"])["findings"].clone();
    assert!(
        !findings.to_string().contains("stroke_thinned"),
        "{findings}"
    );
}

/// Whether the outline covers the point. A point inside a counter lies inside two
/// contours, the ring and its counter, and is white.
fn inked(outline: &Value, at: Point) -> bool {
    let inside = outline
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| {
            BezPath::from_svg(c["path"].as_str().unwrap())
                .unwrap()
                .contains(at)
        })
        .count();
    inside % 2 == 1
}

/// How wide the outline is, from its leftmost point to its rightmost.
fn width(outline: &Value) -> f64 {
    let xs: Vec<f64> = outline
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| {
            let numbers: Vec<f64> = c["path"]
                .as_str()
                .unwrap()
                .split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-'))
                .filter_map(|n| n.parse().ok())
                .collect();
            numbers.into_iter().step_by(2).collect::<Vec<_>>()
        })
        .collect();
    xs.iter().copied().fold(f64::MIN, f64::max) - xs.iter().copied().fold(f64::MAX, f64::min)
}

/// How tall the outline is, from its lowest point to its highest.
fn height(outline: &Value) -> f64 {
    let ys: Vec<f64> = outline
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| {
            let numbers: Vec<f64> = c["path"]
                .as_str()
                .unwrap()
                .split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-'))
                .filter_map(|n| n.parse().ok())
                .collect();
            numbers.into_iter().skip(1).step_by(2).collect::<Vec<_>>()
        })
        .collect();
    ys.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        - ys.iter().copied().fold(f64::INFINITY, f64::min)
}
