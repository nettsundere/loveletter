//! CLI blackbox tests: the two body-text faces of Chinese print beyond the
//! sans, and how a font becomes one of them. The face depends on the pen
//! alone. A broad nib of high contrast gives a Song face (宋体), whose kinds
//! add the cut terminals: a 顿笔 on every 横's right end, and level caps on
//! a 竖. A pointed pen stands for the brush and writes Kai (楷体). Every
//! stroke is pressed where it sets down and where it lifts, the 撇 are
//! fuller, and the whole character is lifted so that its 横 rise. `font
//! info` and `glyph show` report the face under `han_style`, and
//! `terminals[].from` reports that the kind drew each end. The sans (a
//! round pen, or a nib of low contrast) is drawn exactly as before.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};

use super::han_strokes::{edges, thickness, width_at};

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

/// The pen width every face here is drawn with.
const PEN: f64 = 80.0;

/// The pens: the sans the template starts with, a Song nib, the brush.
fn sans() -> Value {
    json!({ "shape": "ellipse", "width": PEN, "contrast": 0.1 })
}
fn song() -> Value {
    json!({ "shape": "ellipse", "width": PEN, "contrast": 0.7 })
}
fn kai() -> Value {
    json!({ "shape": "pointed", "width": PEN, "hairline": 0.6 })
}

/// A Han font with one empty ideograph, `han`, to draw in, under `pen`.
fn han_font(pen: &Value) -> (tempfile::TempDir, PathBuf) {
    let pen = pen.to_string();
    crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[
            &["font", "set-style", "--pen", &pen],
            &[
                "glyph",
                "new",
                "han",
                "--unicode",
                "U+6C38",
                "--advance",
                "1000",
            ],
        ],
    )
}

/// Draw `han` as one stroke and return its outline.
fn draw(font: &Path, stroke: Value) -> Value {
    ok(
        font,
        &[
            "glyph",
            "set-skeleton",
            "han",
            "--strokes",
            &json!([stroke]).to_string(),
        ],
    );
    ok(font, &["glyph", "show", "han"])["glyph"]["outline"].clone()
}

/// The top and bottom of the ink on the upright line through `x`.
fn ink_span(outline: &Value, x: f64) -> (f64, f64) {
    let (mut top, mut bottom) = (f64::NEG_INFINITY, f64::INFINITY);
    for [a, b] in edges(outline) {
        if (a.0 - x) * (b.0 - x) > 0.0 || (a.0 - b.0).abs() < 1e-9 {
            continue;
        }
        let y = a.1 + (x - a.0) / (b.0 - a.0) * (b.1 - a.1);
        top = top.max(y);
        bottom = bottom.min(y);
    }
    assert!(top.is_finite(), "no ink through x = {x}");
    (bottom, top)
}

const HENG: &str = "M 100 500 L 900 500";
const PIE: &str = "M 600 800 L 200 100";

/// A cjk-basic font with the whole Han block composed, so that a review
/// covers every corner of the composed set.
fn composed_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// How many findings of each corner code the review makes: the jogs, the
/// cracks and the pokes that a hairline face used to leave at every junction.
fn corner_codes(review: &Value) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for g in review["glyphs"].as_array().unwrap() {
        for f in g["findings"].as_array().unwrap() {
            let code = f["code"].as_str().unwrap();
            if matches!(
                code,
                "outline_step" | "self_crowding" | "stroke_pokes_through"
            ) {
                *out.entry(code.to_owned()).or_default() += 1;
            }
        }
    }
    out
}

#[test]
fn a_song_nib_ends_every_heng_in_a_dunbi() {
    let (_dir, ds) = han_font(&song());
    assert_eq!(ok(&ds, &["font", "info"])["han_style"], "song");
    let ink = draw(
        &ds,
        json!({ "id": "heng", "role": "heng", "skeleton": HENG }),
    );
    // The body is the nib's hairline. The 顿笔 sits on its right end: a knob
    // that rises well above the body, by at least a third of the pen width.
    let (_, body) = ink_span(&ink, 500.0);
    let (floor, knob) = ink_span(&ink, 895.0);
    assert!(
        knob - body >= PEN / 3.0,
        "the knob rises above the body: {body} -> {knob}"
    );
    // The knob sits on the stroke, not under it: the lower edge runs level.
    let (body_floor, _) = ink_span(&ink, 500.0);
    assert!((floor - body_floor).abs() < 2.0, "{body_floor} vs {floor}");
    // Nothing reaches past the end of the stroke, where the face is cut.
    assert!(
        edges(&ink)
            .iter()
            .all(|[a, b]| a.0 <= 900.5 && b.0 <= 900.5),
        "the face is upright at the end"
    );
    // The kind drew it, and the reply reports that.
    let shown = ok(&ds, &["glyph", "show", "han"]);
    assert_eq!(shown["han_style"], "song", "{shown}");
    let end = &shown["terminals"][0]["end"];
    assert_eq!(end["from"], "kind", "{shown}");
    assert_eq!(end["terminal"]["kind"], "beak", "{shown}");
    assert_eq!(end["terminal"]["side"], "up", "{shown}");
    assert_eq!(shown["terminals"][0]["start"]["from"], "kind", "{shown}");
    assert_eq!(
        shown["terminals"][0]["start"]["terminal"],
        json!({ "kind": "flat", "angle_deg": 90.0 }),
        "{shown}"
    );
    // A 竖 is capped level at both ends.
    draw(
        &ds,
        json!({ "id": "shu", "role": "shu", "skeleton": "M 500 850 L 500 100" }),
    );
    let shown = ok(&ds, &["glyph", "show", "han"]);
    for at in ["start", "end"] {
        assert_eq!(shown["terminals"][0][at]["from"], "kind", "{shown}");
        assert_eq!(
            shown["terminals"][0][at]["terminal"],
            json!({ "kind": "flat", "angle_deg": 0.0 }),
            "{shown}"
        );
    }
}

#[test]
fn the_brush_lifts_a_heng_and_fills_out_a_pie() {
    let (_dir, ds) = han_font(&kai());
    assert_eq!(ok(&ds, &["font", "info"])["han_style"], "kai");
    let ink = draw(
        &ds,
        json!({ "id": "heng", "role": "heng", "skeleton": HENG }),
    );
    // A level skeleton is drawn rising, by about five degrees over its run.
    // It is lifted about its middle, so the character keeps its place.
    let middle = |x: f64| {
        let (bottom, top) = ink_span(&ink, x);
        (bottom + top) / 2.0
    };
    let rise = middle(850.0) - middle(150.0);
    assert!(
        (rise - 700.0 * 5f64.to_radians().tan()).abs() < 8.0,
        "a 横 rises five degrees: {rise}"
    );
    assert!((middle(500.0) - 500.0).abs() < 4.0, "{}", middle(500.0));
    // Pressed where it sets down and where it lifts, rounded both ends.
    let (_, head) = ink_span(&ink, 104.0);
    let (_, body) = ink_span(&ink, 500.0);
    let (_, tail) = ink_span(&ink, 896.0);
    let thick = |x: f64, top: f64| 2.0 * (top - middle(x));
    assert!(
        thick(104.0, head) > thick(500.0, body) * 1.15,
        "a press to start"
    );
    assert!(
        thick(896.0, tail) > thick(500.0, body) * 1.2,
        "a press to end"
    );
    let shown = ok(&ds, &["glyph", "show", "han"]);
    assert_eq!(shown["han_style"], "kai", "{shown}");
    for at in ["start", "end"] {
        assert_eq!(shown["terminals"][0][at]["from"], "kind", "{shown}");
        assert_eq!(shown["terminals"][0][at]["terminal"]["kind"], "round");
    }

    // A fuller 撇 than a Song face's: full past its middle, then a point.
    let lift = |(x, y): (f64, f64)| (x, y + (x - 400.0) * 5f64.to_radians().tan());
    let (a, b) = (lift((600.0, 800.0)), lift((200.0, 100.0)));
    let ink = draw(&ds, json!({ "id": "pie", "role": "pie", "skeleton": PIE }));
    let full = width_at(&ink, a, b, 0.3) / PEN;
    let late = width_at(&ink, a, b, 0.7) / PEN;
    let tip = width_at(&ink, a, b, 0.95) / PEN;
    assert!(full > 0.9, "full at the head: {full}");
    assert!(late > 0.65, "still full past the middle: {late}");
    assert!(tip < 0.3, "to a point: {tip}");
    ok(&ds, &["font", "set-style", "--pen", &song().to_string()]);
    let ink = ok(&ds, &["glyph", "show", "han"])["glyph"]["outline"].clone();
    let (a, b) = ((600.0, 800.0), (200.0, 100.0));
    let song_late = width_at(&ink, a, b, 0.7) / width_at(&ink, a, b, 0.3);
    assert!(
        late / full > song_late + 0.1,
        "fuller than the Song 撇: {} vs {song_late}",
        late / full
    );
}

#[test]
fn the_sans_is_untouched() {
    let (_dir, ds) = han_font(&sans());
    assert_eq!(ok(&ds, &["font", "info"])["han_style"], "sans");
    let ink = draw(
        &ds,
        json!({ "id": "heng", "role": "heng", "skeleton": HENG }),
    );
    // Level, plain, the same height at its end as in its body.
    let (_, body) = ink_span(&ink, 500.0);
    let (_, end) = ink_span(&ink, 895.0);
    assert!((end - body).abs() < 0.5, "no knob: {body} vs {end}");
    let middle = |x: f64| {
        let (bottom, top) = ink_span(&ink, x);
        (bottom + top) / 2.0
    };
    assert!((middle(850.0) - middle(150.0)).abs() < 0.5, "no rise");
    let shown = ok(&ds, &["glyph", "show", "han"]);
    assert_eq!(shown["han_style"], "sans", "{shown}");
    assert_eq!(shown["terminals"][0]["end"]["from"], "default", "{shown}");
    assert_eq!(shown["terminals"][0]["end"]["terminal"]["kind"], "butt");
    // A round pen also gives the sans, whatever its contrast number.
    let round = json!({ "shape": "round", "width": PEN, "contrast": 0.9 });
    ok(&ds, &["font", "set-style", "--pen", &round.to_string()]);
    assert_eq!(ok(&ds, &["font", "info"])["han_style"], "sans");
    let ink = ok(&ds, &["glyph", "show", "han"])["glyph"]["outline"].clone();
    assert!((thickness(&ink, (500.0, 500.0), (0.0, 1.0)) - PEN).abs() < 1.0);
    // A glyph with no Han kind has no Han style to speak of.
    draw(
        &ds,
        json!({ "id": "stem", "role": "stem", "skeleton": "M 500 800 L 500 100" }),
    );
    assert!(
        ok(&ds, &["glyph", "show", "han"])
            .get("han_style")
            .is_none(),
        "no Han kinds, no face"
    );
}

#[test]
fn song_and_kai_draw_the_composed_block_without_the_hairlines_corner_faults() {
    let (_dir, ds) = composed_font();
    // The sans is the baseline: its own real corner faults are the floor.
    let hei = corner_codes(&ok(&ds, &["font", "review"]));
    let outline = |ds: &Path| ok(ds, &["glyph", "show", "uni5668"])["glyph"]["outline"].clone();
    let hei_outline = outline(&ds);

    // Song: the same composed block, drawn with the hairline 横. Its
    // outline changes (a 口's box is drawn flush, its 横 hairline). Its
    // corner faults drop back to the sans's own count, not the hundreds that
    // the hairline used to leave at every junction.
    ok(&ds, &["font", "set-style", "--pen", &song().to_string()]);
    let song_outline = outline(&ds);
    assert!(song_outline != hei_outline, "Song draws differently");
    let song_review = corner_codes(&ok(&ds, &["font", "review"]));
    let count = |codes: &BTreeMap<String, usize>, c: &str| codes.get(c).copied().unwrap_or(0);
    assert!(
        count(&song_review, "outline_step") + count(&song_review, "self_crowding")
            <= count(&hei, "outline_step") + count(&hei, "self_crowding") + 15,
        "Song steps and cracks fall to the sans's own: {hei:?} vs {song_review:?}"
    );

    // Kai: the brush. Its outline differs again, and its pokes drop to the
    // sans's own count, not one for every 折 that the brush pressed past.
    ok(&ds, &["font", "set-style", "--pen", &kai().to_string()]);
    let kai_outline = outline(&ds);
    assert!(
        kai_outline != hei_outline && kai_outline != song_outline,
        "Kai draws differently again"
    );
    let kai_review = corner_codes(&ok(&ds, &["font", "review"]));
    assert!(
        count(&kai_review, "stroke_pokes_through") <= count(&hei, "stroke_pokes_through") + 15,
        "Kai pokes fall to the sans's own: {hei:?} vs {kai_review:?}"
    );
    // One pen, one face: each set-style was its own undo step.
    assert_eq!(ok(&ds, &["font", "info"])["han_style"], "kai");
}

#[test]
fn the_schema_names_each_face_and_the_pen_that_draws_it() {
    let schema = crate::schema();
    let faces = schema["han_style"]["oneOf"]
        .as_array()
        .expect("each face is described");
    for (face, han, pen) in [
        ("sans", "黑体", "round"),
        ("song", "宋体", "contrast"),
        ("kai", "楷体", "pointed"),
    ] {
        let row = faces
            .iter()
            .find(|r| r["const"] == face)
            .unwrap_or_else(|| panic!("{face}: {faces:?}"));
        let text = row["description"].as_str().unwrap_or_default();
        assert!(text.contains(han) && text.contains(pen), "{face}: {text}");
    }
    let rows = schema["commands"].to_string();
    assert!(
        rows.contains("han_style"),
        "font info and glyph show say so"
    );
}
