//! CLI blackbox tests: round dots overshoot the baseline as bowls do.
//! - A period, the dots of a colon, an ellipsis, `!` and `?` dip under the
//!   line as far as the round letters. This holds in every style, and in
//!   the joined script, whose lighter pen once left them floating.
//! - A drop drawn as a shape does the same.
//! - The middle dot stays at the middle of the x-height, and over its stem
//!   in an italic.
//! - The review names a dot drawn by hand that rests exactly on the line.
//!
//! The tests measure the outlines that the CLI reports; the apps only draw them.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use kurbo::{BezPath, Rect, Shape};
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

/// A new font from `template`, with every glyph accepted.
fn accepted(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The glyph's outline in `style`, one path per contour.
fn contours(font: &Path, style: &str, glyph: &str) -> Vec<BezPath> {
    ok(font, &["--in-style", style, "glyph", "show", glyph])["glyph"]["outline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| BezPath::from_svg(c["path"].as_str().unwrap()).unwrap())
        .collect()
}

fn ink(paths: &[BezPath]) -> Rect {
    paths
        .iter()
        .map(Shape::bounding_box)
        .reduce(|a, b| a.union(b))
        .unwrap()
}

/// The lowest contour of a glyph: the dot that rests on the line.
fn lowest(paths: &[BezPath]) -> Rect {
    paths
        .iter()
        .map(Shape::bounding_box)
        .min_by(|a, b| a.y0.total_cmp(&b.y0))
        .unwrap()
}

/// What the review reports for `glyph`, by code.
fn finding(font: &Path, glyph: &str, code: &str) -> Option<Value> {
    ok(font, &["glyph", "review", glyph])["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == code)
        .cloned()
}

#[test]
fn every_dot_on_the_baseline_dips_as_far_as_the_round_letters() {
    let (_dir, ds) = accepted("latin-basic");
    ok(&ds, &["font", "add-style", "Bold"]);
    for style in ["Regular", "Bold"] {
        let o = ink(&contours(&ds, style, "o")).y0;
        assert!(o < -5.0, "{style}: the o dips: {o}");
        for glyph in ["period", "colon", "ellipsis", "exclam", "question"] {
            let dot = lowest(&contours(&ds, style, glyph));
            assert!(
                (dot.y0 - o).abs() <= 1.0,
                "{style} {glyph}: its dot reaches {} where the o reaches {o}",
                dot.y0
            );
            // The dot moved as a whole, so it is still as round as the pen draws it.
            assert!(
                (dot.width() - dot.height()).abs() < 0.12 * dot.width(),
                "{style} {glyph}: {dot:?}"
            );
        }
    }
    // The lighter pen of the joined script left its dots 13 units above the
    // line. Now they rest under it.
    let (_dir, hand) = accepted("latin-cursive");
    let o = ink(&contours(&hand, "Regular", "o")).y0;
    for glyph in ["period", "colon", "exclam", "question"] {
        let dot = lowest(&contours(&hand, "Regular", glyph));
        assert!(
            (dot.y0 - o).abs() <= 1.0,
            "cursive {glyph}: {} against the o's {o}",
            dot.y0
        );
        assert!(finding(&hand, glyph, "punctuation_dot_off_baseline").is_none());
    }
}

#[test]
fn the_middle_dot_stays_on_the_middle_of_the_x_height_in_every_style() {
    let (_dir, ds) = accepted("latin-basic");
    ok(&ds, &["font", "add-style", "Bold"]);
    ok(&ds, &["font", "add-style", "Italic"]);
    ok(
        &ds,
        &[
            "--in-style",
            "Italic",
            "font",
            "set-metrics",
            "--italic-angle",
            "-12",
        ],
    );
    let x_height = ok(&ds, &["font", "info"])["metrics"]["x_height"]
        .as_f64()
        .unwrap();
    for (style, angle) in [("Regular", 0.0_f64), ("Bold", 0.0), ("Italic", -12.0)] {
        let dot = ink(&contours(&ds, style, "middledot")).center();
        assert!(
            (dot.y - x_height / 2.0).abs() <= 1.0,
            "{style}: the middle dot at {dot:?}, the x-height's middle {}",
            x_height / 2.0
        );
        // The middle dot stands over the period's own dot, read upright. The
        // slant moves nothing at the middle of the x-height. So an italic's
        // middle dot stands where its period would stand once set upright.
        let period = ink(&contours(&ds, style, "period")).center();
        let t = (-angle).to_radians().tan();
        let upright_x = period.x - t * (period.y - x_height / 2.0);
        assert!(
            (dot.x - upright_x).abs() <= 1.0,
            "{style}: {dot:?} over a period at {period:?} (upright x {upright_x})"
        );
    }
}

#[test]
fn a_drop_drawn_on_the_baseline_overshoots_it() {
    let (_dir, ds) = accepted("latin-basic");
    let o = ink(&contours(&ds, "Regular", "o")).y0;
    ok(&ds, &["glyph", "set-skeleton", "period", "--strokes", "[]"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-shapes",
            "period",
            "--shapes",
            r#"[{"kind":"drop","cx":110,"cy":40,"r":40}]"#,
        ],
    );
    let drop = ink(&contours(&ds, "Regular", "period"));
    assert!((drop.y0 - o).abs() <= 1.0, "{drop:?} against the o's {o}");
}

#[test]
fn a_dot_drawn_by_hand_resting_on_the_baseline_is_named() {
    let (_dir, ds) = accepted("latin-basic");
    // All dots of a new template dip, so the review reports nothing.
    let fresh = ok(&ds, &["font", "review"]);
    assert!(
        !fresh.to_string().contains("round_dot_on_baseline"),
        "{fresh}"
    );
    ok(&ds, &["glyph", "bake", "period"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-outline",
            "period",
            "--outline",
            r#"[{"path":"M 110 0 C 132 0 150 18 150 40 C 150 62 132 80 110 80 C 88 80 70 62 70 40 C 70 18 88 0 110 0 Z"}]"#,
        ],
    );
    let named = finding(&ds, "period", "round_dot_on_baseline")
        .expect("a dot resting exactly on the baseline is named");
    assert!(
        named["message"].as_str().unwrap().contains("baseline"),
        "{named}"
    );
    assert!(
        named["fix"]
            .as_str()
            .unwrap()
            .starts_with("glyph set-outline period"),
        "{named}"
    );
    // Once the dot is moved down as the fix suggests, the review reports nothing.
    ok(
        &ds,
        &[
            "glyph",
            "set-outline",
            "period",
            "--outline",
            r#"[{"path":"M 110 -10 C 132 -10 150 8 150 30 C 150 52 132 70 110 70 C 88 70 70 52 70 30 C 70 8 88 -10 110 -10 Z"}]"#,
        ],
    );
    assert!(finding(&ds, "period", "round_dot_on_baseline").is_none());
}

#[test]
fn an_alternate_of_a_dot_dips_as_its_dot_does_and_a_part_stays_put() {
    let (_dir, ds) = accepted("latin-basic");
    let o = ink(&contours(&ds, "Regular", "o")).y0;
    let dot = r#"[{"id":"dot","role":"stem","skeleton":"M 110 40 L 110 41","start":{"kind":"round"},"end":{"kind":"round"}}]"#;
    // A glyph with no code point is a part until something sets it in
    // text. It is drawn where its numbers put it.
    ok(&ds, &["glyph", "new", "period.alt", "--advance", "220"]);
    ok(
        &ds,
        &["glyph", "set-skeleton", "period.alt", "--strokes", dot],
    );
    let part = ink(&contours(&ds, "Regular", "period.alt"));
    assert!(part.y0 > o + 5.0, "a part keeps its drawing: {part:?}");
    // Once it becomes the period's alternate, it stands where the period
    // would and dips with it, at once and after a redraw.
    ok(
        &ds,
        &[
            "glyph",
            "alternate",
            "period.alt",
            "--of",
            "period",
            "--feature",
            "ss01",
        ],
    );
    let alt = ink(&contours(&ds, "Regular", "period.alt"));
    assert!((alt.y0 - o).abs() <= 1.0, "{alt:?} against the o's {o}");
    assert!(
        (alt.width() - alt.height()).abs() < 0.12 * alt.width(),
        "{alt:?}"
    );
    ok(
        &ds,
        &["glyph", "set-skeleton", "period.alt", "--strokes", dot],
    );
    let redrawn = ink(&contours(&ds, "Regular", "period.alt"));
    assert!((redrawn.y0 - o).abs() <= 1.0, "{redrawn:?}");
    assert!(finding(&ds, "period.alt", "round_dot_on_baseline").is_none());
    // Undo puts the part back where it was drawn.
    for _ in 0..2 {
        let history = ok(&ds, &["history", "--limit", "5"]);
        let latest = history["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["applied"] == true)
            .unwrap();
        let id = latest["id"].as_u64().unwrap().to_string();
        ok(&ds, &["undo", "--id", &id]);
    }
    let back = ink(&contours(&ds, "Regular", "period.alt"));
    assert!(
        (back.y0 - part.y0).abs() < 0.01,
        "{back:?} against {part:?}"
    );
}
