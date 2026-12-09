//! CLI blackbox tests: the Han stroke kinds. A stroke whose role is a Han
//! kind (横 竖 撇 捺 点 提 折 钩) is drawn with the kind's shape, relative to
//! the pen. A 撇 tapers, a 捺 swells into a foot cut flat, a 点 swells to
//! its end, a 钩 flicks out of its corner, and a 折 turns square. The pen
//! sets how far each shape goes. A monoline or low-contrast pen draws a
//! restrained sans (黑体). A pen of high contrast, or a pointed pen, draws
//! the brush's full shapes. A width or an end that the stroke sets
//! overrides its kind.
#![allow(clippy::expect_used, clippy::unwrap_used)]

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

/// The pen for every measurement here: round, 80 wide, so a stroke's
/// thickness is its width factor times 80 in any direction.
const PEN: f64 = 80.0;

/// A Han font with a round pen and one empty ideograph, `han`, to draw in.
fn han_font() -> (tempfile::TempDir, PathBuf) {
    let pen = json!({ "shape": "round", "width": PEN, "contrast": 0.0 }).to_string();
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
    outline(font)
}

fn outline(font: &Path) -> Value {
    ok(font, &["glyph", "show", "han"])["glyph"]["outline"].clone()
}

/// The outline's edges as straight pieces, with curves cut into short lines.
pub(super) fn edges(outline: &Value) -> Vec<[(f64, f64); 2]> {
    let mut out = Vec::new();
    for contour in outline.as_array().unwrap() {
        let d = contour["path"].as_str().unwrap();
        let mut tokens: Vec<String> = Vec::new();
        let mut number = String::new();
        for c in d.chars() {
            if c.is_ascii_alphabetic() && c != 'e' {
                if !number.is_empty() {
                    tokens.push(std::mem::take(&mut number));
                }
                tokens.push(c.to_string());
            } else if c == ',' || c.is_whitespace() {
                if !number.is_empty() {
                    tokens.push(std::mem::take(&mut number));
                }
            } else if c == '-' && !number.is_empty() && !number.ends_with('e') {
                tokens.push(std::mem::take(&mut number));
                number.push(c);
            } else {
                number.push(c);
            }
        }
        if !number.is_empty() {
            tokens.push(number);
        }
        let mut i = 0;
        let mut at = (0.0, 0.0);
        let mut start = at;
        let mut cmd = 'M';
        let num = |i: &mut usize| -> f64 {
            let v = tokens[*i].parse::<f64>().unwrap();
            *i += 1;
            v
        };
        while i < tokens.len() {
            if let Some(c) = tokens[i].chars().next().filter(char::is_ascii_alphabetic) {
                cmd = c;
                i += 1;
                if c == 'Z' || c == 'z' {
                    out.push([at, start]);
                    at = start;
                    continue;
                }
            }
            match cmd {
                'M' => {
                    at = (num(&mut i), num(&mut i));
                    start = at;
                    cmd = 'L';
                }
                'L' => {
                    let p = (num(&mut i), num(&mut i));
                    out.push([at, p]);
                    at = p;
                }
                'Q' => {
                    let c = (num(&mut i), num(&mut i));
                    let p = (num(&mut i), num(&mut i));
                    let mut prev = at;
                    for k in 1..=16 {
                        let t = k as f64 / 16.0;
                        let u = 1.0 - t;
                        let q = (
                            u * u * at.0 + 2.0 * u * t * c.0 + t * t * p.0,
                            u * u * at.1 + 2.0 * u * t * c.1 + t * t * p.1,
                        );
                        out.push([prev, q]);
                        prev = q;
                    }
                    at = p;
                }
                'C' => {
                    let c1 = (num(&mut i), num(&mut i));
                    let c2 = (num(&mut i), num(&mut i));
                    let p = (num(&mut i), num(&mut i));
                    let mut prev = at;
                    for k in 1..=16 {
                        let t = k as f64 / 16.0;
                        let u = 1.0 - t;
                        let b = |a: f64, b: f64, c: f64, d: f64| {
                            u * u * u * a
                                + 3.0 * u * u * t * b
                                + 3.0 * u * t * t * c
                                + t * t * t * d
                        };
                        let q = (b(at.0, c1.0, c2.0, p.0), b(at.1, c1.1, c2.1, p.1));
                        out.push([prev, q]);
                        prev = q;
                    }
                    at = p;
                }
                other => panic!("unexpected path command {other} in {d}"),
            }
        }
    }
    out
}

/// How thick the ink is through `at`, measured across `dir`: from the
/// nearest edge on one side to the nearest on the other.
pub(super) fn thickness(outline: &Value, at: (f64, f64), dir: (f64, f64)) -> f64 {
    let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
    let d = (dir.0 / len, dir.1 / len);
    let (mut ahead, mut behind) = (f64::INFINITY, f64::NEG_INFINITY);
    for [a, b] in edges(outline) {
        let e = (b.0 - a.0, b.1 - a.1);
        let denom = d.0 * e.1 - d.1 * e.0;
        if denom.abs() < 1e-12 {
            continue;
        }
        let w = (a.0 - at.0, a.1 - at.1);
        let s = (w.0 * e.1 - w.1 * e.0) / denom;
        let u = (w.0 * d.1 - w.1 * d.0) / denom;
        if (0.0..=1.0).contains(&u) {
            if s >= 0.0 {
                ahead = ahead.min(s);
            } else {
                behind = behind.max(s);
            }
        }
    }
    assert!(
        ahead.is_finite() && behind.is_finite(),
        "no ink through {at:?}"
    );
    ahead - behind
}

/// Whether `p` is inside the outline (even-odd).
fn inked(outline: &Value, p: (f64, f64)) -> bool {
    edges(outline)
        .iter()
        .filter(|[a, b]| {
            (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0)
        })
        .count()
        % 2
        == 1
}

/// The point at fraction `share` of the way from `a` to `b`, and the
/// direction across.
fn along(a: (f64, f64), b: (f64, f64), share: f64) -> ((f64, f64), (f64, f64)) {
    let p = (a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share);
    (p, (-(b.1 - a.1), b.0 - a.0))
}

pub(super) fn width_at(outline: &Value, a: (f64, f64), b: (f64, f64), share: f64) -> f64 {
    let (p, across) = along(a, b, share);
    thickness(outline, p, across)
}

#[test]
fn a_pie_tapers_to_a_point_from_the_full_pen() {
    let (_dir, ds) = han_font();
    let (a, b) = ((600.0, 800.0), (200.0, 100.0));
    let ink = draw(
        &ds,
        json!({ "id": "pie", "role": "pie", "skeleton": "M 600 800 L 200 100" }),
    );
    let head = width_at(&ink, a, b, 0.2);
    let tail = width_at(&ink, a, b, 0.95);
    assert!((head - PEN).abs() < 3.0, "full at the head: {head}");
    // A monoline pen draws a sans: the taper stops near half the pen width,
    // not at a brush's point (the high-contrast pen below draws that).
    assert!(
        tail < 0.7 * PEN && tail > 0.4 * PEN,
        "a sans taper near the end: {tail}"
    );
    // The taper is drawn as the kind requires, and `glyph show` reports it.
    let shown = ok(&ds, &["glyph", "show", "han"]);
    assert_eq!(shown["glyph"]["strokes"][0]["role"], "pie", "{shown}");
    assert_eq!(shown["terminals"][0]["end"]["from"], "kind", "{shown}");
}

#[test]
fn a_na_swells_into_a_foot_cut_flat() {
    let (_dir, ds) = han_font();
    let (a, b) = ((300.0, 800.0), (800.0, 100.0));
    let ink = draw(
        &ds,
        json!({ "id": "na", "role": "na", "skeleton": "M 300 800 L 800 100" }),
    );
    let entry = width_at(&ink, a, b, 0.1);
    let foot = width_at(&ink, a, b, 0.88);
    assert!(entry < PEN, "enters lighter than the pen: {entry}");
    // A sans foot: a third wider than the pen, not half again as wide like
    // a brush's foot.
    assert!(foot > 1.2 * PEN, "flares toward the foot: {foot}");
    let shown = ok(&ds, &["glyph", "show", "han"]);
    let end = &shown["terminals"][0]["end"];
    assert_eq!(end["from"], "kind", "{shown}");
    assert_eq!(end["terminal"]["kind"], "flat", "{shown}");
    // The cut is turned toward level, not square across the stroke.
    let cut = end["terminal"]["angle_deg"].as_f64().unwrap();
    assert!(cut.abs() < 20.0, "a nearly level foot: {cut}");
}

#[test]
fn a_dian_is_a_teardrop() {
    let (_dir, ds) = han_font();
    let (a, b) = ((400.0, 640.0), (540.0, 460.0));
    let ink = draw(
        &ds,
        json!({ "id": "dian", "role": "点", "skeleton": "M 400 640 L 540 460" }),
    );
    let head = width_at(&ink, a, b, 0.1);
    let body = width_at(&ink, a, b, 0.75);
    // A sans dot swells by a quarter from a full head. A brush's teardrop
    // (drawn by the high-contrast pen below) starts narrow.
    assert!(body / head > 1.15, "swells to its end: {head} -> {body}");
    let shown = ok(&ds, &["glyph", "show", "han"]);
    assert_eq!(shown["glyph"]["strokes"][0]["role"], "dian", "{shown}");
    assert_eq!(shown["terminals"][0]["start"]["terminal"]["kind"], "round");
    assert_eq!(shown["terminals"][0]["end"]["terminal"]["kind"], "round");
}

#[test]
fn a_heng_zhe_gou_turns_a_square_shoulder_and_flicks_a_hook() {
    let (_dir, ds) = han_font();
    let ink = draw(
        &ds,
        json!({
            "id": "hengzhegou", "role": "gou",
            "skeleton": "M 200 700 L 700 700 L 700 150 L 580 230",
        }),
    );
    // Full weight along the 横 and down the 竖, the corner too.
    let heng = thickness(&ink, (400.0, 700.0), (0.0, 1.0));
    let shu = thickness(&ink, (700.0, 400.0), (1.0, 0.0));
    // Just under the 横's lower edge (660), where only the 竖's edges cross.
    let at_corner = thickness(&ink, (700.0, 650.0), (1.0, 0.0));
    assert!((heng - PEN).abs() < 3.0, "{heng}");
    assert!((shu - PEN).abs() < 3.0, "{shu}");
    assert!(
        (at_corner - PEN).abs() < 3.0,
        "no dip at the 折: {at_corner}"
    );
    // The shoulder is square: a round join would leave this corner white.
    assert!(inked(&ink, (737.0, 737.0)), "a square shoulder at the 折");
    // The hook leaves the 竖 at full width and ends in a point.
    let (a, b) = ((700.0, 150.0), (580.0, 230.0));
    let hook_tip = width_at(&ink, a, b, 0.9);
    // A sans hook is a short wedge: well under the pen near its tip, not
    // a brush's needle.
    assert!(
        hook_tip < 0.55 * PEN,
        "the hook flicks to a wedge: {hook_tip}"
    );
}

/// The same four kinds under a pen of high contrast: a Song face, drawn
/// with the brush's full shapes. The test compares ratios along one stroke,
/// so the ellipse's own width across that direction cancels out.
#[test]
fn a_high_contrast_pen_draws_the_brush_shapes() {
    let (_dir, ds) = han_font();
    let pen = json!({ "shape": "ellipse", "width": PEN, "contrast": 0.7 });
    ok(&ds, &["font", "set-style", "--pen", &pen.to_string()]);
    let (a, b) = ((600.0, 800.0), (200.0, 100.0));
    let ink = draw(
        &ds,
        json!({ "id": "pie", "role": "pie", "skeleton": "M 600 800 L 200 100" }),
    );
    let (head, tail) = (width_at(&ink, a, b, 0.2), width_at(&ink, a, b, 0.95));
    assert!(tail / head < 0.3, "a 撇 to a point: {head} -> {tail}");
    let (a, b) = ((300.0, 800.0), (800.0, 100.0));
    let ink = draw(
        &ds,
        json!({ "id": "na", "role": "na", "skeleton": "M 300 800 L 800 100" }),
    );
    let (entry, foot) = (width_at(&ink, a, b, 0.1), width_at(&ink, a, b, 0.88));
    assert!(foot / entry > 1.7, "a broad foot: {entry} -> {foot}");
    let (a, b) = ((400.0, 640.0), (540.0, 460.0));
    let ink = draw(
        &ds,
        json!({ "id": "dian", "role": "dian", "skeleton": "M 400 640 L 540 460" }),
    );
    let (head, body) = (width_at(&ink, a, b, 0.1), width_at(&ink, a, b, 0.75));
    assert!(body / head > 1.7, "a teardrop: {head} -> {body}");
    let ink = draw(
        &ds,
        json!({
            "id": "hengzhegou", "role": "gou",
            "skeleton": "M 200 700 L 700 700 L 700 150 L 580 230",
        }),
    );
    // Measured along the flick, clear of the stem it leaves: halfway and
    // near its tip.
    let (a, b) = ((700.0, 150.0), (580.0, 230.0));
    let (mid, tip) = (width_at(&ink, a, b, 0.5), width_at(&ink, a, b, 0.9));
    assert!(tip / mid < 0.55, "a needle hook: {mid} -> {tip}");
    // Only the pen sets the shapes: a round pen of the same width draws a
    // sans again, with no setting changed.
    let pen = json!({ "shape": "round", "width": PEN, "contrast": 0.0 });
    ok(&ds, &["font", "set-style", "--pen", &pen.to_string()]);
    let ink = outline(&ds);
    let (mid, tip) = (width_at(&ink, a, b, 0.5), width_at(&ink, a, b, 0.9));
    assert!(tip / mid > 0.58, "a wedge again: {mid} -> {tip}");
}

#[test]
fn a_width_or_end_the_stroke_names_wins_over_its_kind() {
    let (_dir, ds) = han_font();
    let (a, b) = ((600.0, 800.0), (200.0, 100.0));
    let ink = draw(
        &ds,
        json!({
            "id": "pie", "role": "pie", "skeleton": "M 600 800 L 200 100",
            "width": { "kind": "keyframes", "keys": [[0.0, 1.0], [1.0, 1.0]] },
        }),
    );
    let tail = width_at(&ink, a, b, 0.95);
    assert!((tail - PEN).abs() < 3.0, "the stroke's own width: {tail}");
    // An end set on the stroke overrides the kind's end.
    ok(
        &ds,
        &[
            "glyph", "set-end", "han", "--stroke", "pie", "--at", "end", "--kind", "round",
        ],
    );
    let shown = ok(&ds, &["glyph", "show", "han"]);
    assert_eq!(shown["terminals"][0]["end"]["from"], "stroke", "{shown}");
}

#[test]
fn the_pen_sets_the_weight_of_every_kind() {
    let (_dir, ds) = han_font();
    let (a, b) = ((600.0, 800.0), (200.0, 100.0));
    draw(
        &ds,
        json!({ "id": "pie", "role": "pie", "skeleton": "M 600 800 L 200 100" }),
    );
    let pen = json!({ "shape": "round", "width": 120.0, "contrast": 0.0 });
    ok(&ds, &["glyph", "set-pen", "han", "--pen", &pen.to_string()]);
    let ink = outline(&ds);
    let head = width_at(&ink, a, b, 0.2);
    let tail = width_at(&ink, a, b, 0.95);
    assert!(
        (head - 120.0).abs() < 4.0,
        "a heavier pen, a heavier 撇: {head}"
    );
    assert!(tail < 0.7 * 120.0, "still a taper, by the pen: {tail}");
}

#[test]
fn set_role_gives_one_stroke_a_kind_and_says_plainly_what_it_takes() {
    let (_dir, ds) = han_font();
    let (a, b) = ((600.0, 800.0), (200.0, 100.0));
    let plain = draw(
        &ds,
        json!({ "id": "s", "role": "stem", "skeleton": "M 600 800 L 200 100" }),
    );
    assert!((width_at(&plain, a, b, 0.95) - PEN).abs() < 3.0);
    ok(
        &ds,
        &["glyph", "set-role", "han", "--stroke", "s", "--role", "撇"],
    );
    let shown = ok(&ds, &["glyph", "show", "han"]);
    assert_eq!(shown["glyph"]["strokes"][0]["role"], "pie", "{shown}");
    assert!(width_at(&outline(&ds), a, b, 0.95) < 0.7 * PEN);
    // One undo step takes it back.
    let latest = ok(&ds, &["history"])["entries"][0]["id"].to_string();
    ok(&ds, &["undo", "--id", &latest]);
    let shown = ok(&ds, &["glyph", "show", "han"]);
    assert_eq!(shown["glyph"]["strokes"][0]["role"], "stem", "{shown}");

    let wrong = run(
        &ds,
        &[
            "glyph", "set-role", "han", "--stroke", "s", "--role", "swoosh",
        ],
    );
    assert_eq!(wrong["ok"], false, "{wrong}");
    let hint = wrong["error"]["hint"].as_str().unwrap();
    assert!(hint.contains("pie") && hint.contains("撇"), "{hint}");
    let missing = run(
        &ds,
        &[
            "glyph", "set-role", "han", "--stroke", "nope", "--role", "pie",
        ],
    );
    assert_eq!(missing["error"]["code"], "not_found", "{missing}");
    assert!(
        missing["error"]["hint"].as_str().unwrap().contains('s'),
        "{missing}"
    );
}

#[test]
fn a_fresh_han_font_draws_its_strokes_by_kind() {
    let template = {
        let out = loveletter()
            .args(["template", "show", "cjk-basic"])
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        v["result"].clone()
    };
    let glyphs = template["glyphs"].as_array().expect("glyphs");
    let ren = glyphs
        .iter()
        .find(|g| g["name"] == "uni4EBA")
        .expect("人 is in the template");
    let roles: Vec<&str> = ren["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["pie", "na"], "{ren}");
    // No stroke of the template is left with a Latin role.
    for g in glyphs {
        for s in g["strokes"].as_array().into_iter().flatten() {
            let role = s["role"].as_str().unwrap_or("stem");
            assert!(
                ["heng", "shu", "pie", "na", "dian", "ti", "zhe", "gou"].contains(&role),
                "{} {}: {role}",
                g["name"],
                s["id"]
            );
        }
    }
}

#[test]
fn the_schema_describes_every_kind() {
    let schema = crate::schema();
    let roles = &schema["op"]["$defs"]["StrokeRole"]["oneOf"];
    let described: Vec<(String, String)> = roles
        .as_array()
        .expect("each role is described")
        .iter()
        .map(|r| {
            (
                r["const"].as_str().unwrap_or_default().to_owned(),
                r["description"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    for (kind, han) in [
        ("heng", "横"),
        ("shu", "竖"),
        ("pie", "撇"),
        ("na", "捺"),
        ("dian", "点"),
        ("ti", "提"),
        ("zhe", "折"),
        ("gou", "钩"),
    ] {
        assert!(
            described.iter().any(|(k, d)| k == kind && d.contains(han)),
            "{kind}: {described:?}"
        );
    }
}

#[test]
fn a_font_with_han_kinds_says_an_older_build_cannot_read_it() {
    let (dir, _ds) = han_font();
    let lib =
        std::fs::read_to_string(dir.path().join("Han-Regular.ufo").join("lib.plist")).unwrap();
    assert!(
        lib.contains(&format!(
            "<key>com.loveletter.format</key>\n\t<integer>{}</integer>",
            crate::format_number::newest()
        )),
        "{lib}"
    );
}

#[test]
fn a_short_hook_flicks_clear_of_its_stem_under_any_pen() {
    // 扌's 竖钩, drawn with a flick shorter than the pen. If the flick were
    // kept as drawn, its tip would stay inside the 竖 and show as a jog on
    // its edge.
    let (_dir, ds) = han_font();
    let leftmost = |ink: &Value| {
        edges(ink)
            .iter()
            .flat_map(|e| e.iter())
            .filter(|(_, y)| *y < 300.0)
            .map(|(x, _)| *x)
            .fold(f64::INFINITY, f64::min)
    };
    for pen in [PEN, 1.6 * PEN] {
        let style = json!({ "shape": "round", "width": pen, "contrast": 0.0 });
        ok(&ds, &["font", "set-style", "--pen", &style.to_string()]);
        let ink = draw(
            &ds,
            json!({ "id": "shugou", "role": "gou", "skeleton": "M 500 800 L 500 100 L 470 152" }),
        );
        // The whole tip lies left of the 竖's left edge.
        let edge = 500.0 - pen / 2.0;
        assert!(
            leftmost(&ink) < edge - 0.15 * pen,
            "pen {pen}: the hook reaches {} against the stem's edge {edge}",
            leftmost(&ink)
        );
        let review = ok(&ds, &["glyph", "review", "han"]);
        assert!(
            !review.to_string().contains("outline_step"),
            "pen {pen}: {review}"
        );
    }
    // A flick long enough already is drawn as it is.
    let ink = draw(
        &ds,
        json!({ "id": "shugou", "role": "gou", "skeleton": "M 500 800 L 500 100 L 380 170" }),
    );
    let reach = leftmost(&ink);
    assert!(reach > 380.0 - PEN && reach < 380.0, "{reach}");
}
