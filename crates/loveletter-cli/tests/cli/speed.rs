//! CLI blackbox tests for the pen's `speed`, which imitates the ink of a
//! quick hand. A higher speed thins upstrokes and long straight runs, and
//! leaves more ink in tight turns and at stroke ends. At 0 the drawing is
//! exactly what it was. 0 is the default, and the value for every font saved
//! before `speed` existed.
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

/// A Latin font with every placeholder accepted.
fn derived_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "latin-basic",
        ],
        &[&["glyph", "derive", "--all"]],
    )
}

fn outline(font: &Path, name: &str) -> Value {
    ok(font, &["glyph", "show", name])["glyph"]["outline"].clone()
}

fn set_pen(font: &Path, pen: &Value) {
    ok(font, &["font", "set-style", "--pen", &pen.to_string()]);
}

/// The outline's edges as straight pieces, with curves cut into short lines.
fn edges(outline: &Value) -> Vec<[(f64, f64); 2]> {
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
fn thickness(outline: &Value, at: (f64, f64), dir: (f64, f64)) -> f64 {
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

fn round_pen(speed: Option<f64>) -> Value {
    let mut pen = json!({ "shape": "round", "width": 80.0, "contrast": 0.0 });
    if let Some(s) = speed {
        pen["speed"] = json!(s);
    }
    pen
}

/// Redraw `l` as one long diagonal upstroke, and `u` as a turn as tight as a
/// small bowl's. Each is a single stroke with plain ends, so that nothing
/// else changes their shape.
fn draw_probes(font: &Path) {
    let one = |id: &str, d: &str| {
        json!([{
            "id": id, "role": "stem", "skeleton": d,
            "start": { "kind": "butt" }, "end": { "kind": "butt" },
        }])
        .to_string()
    };
    ok(
        font,
        &[
            "glyph",
            "set-skeleton",
            "l",
            "--strokes",
            &one("up", "M 100 0 L 400 600"),
        ],
    );
    ok(
        font,
        &[
            "glyph",
            "set-skeleton",
            "u",
            "--strokes",
            &one(
                "turn",
                "M 100 500 L 100 200 C 100 40 300 40 300 200 L 300 500",
            ),
        ],
    );
}

#[test]
fn speed_zero_draws_exactly_as_a_pen_without_speed() {
    let (_dir, ds) = derived_font();
    let names = ["a", "e", "g", "n", "o", "s", "R"];
    let before: Vec<Value> = names.iter().map(|n| outline(&ds, n)).collect();
    let mut pen = ok(&ds, &["font", "info"])["style"]["pen"].clone();
    assert!(pen.get("speed").is_none(), "a new font has no speed: {pen}");
    pen["speed"] = json!(0.0);
    set_pen(&ds, &pen);
    let after: Vec<Value> = names.iter().map(|n| outline(&ds, n)).collect();
    assert_eq!(before, after, "speed 0 must not move a single point");
    // Speed 0 is not written to the file, so a font saved with it loads as
    // before.
    let saved = ok(&ds, &["font", "info"])["style"]["pen"].clone();
    assert!(saved.get("speed").is_none(), "{saved}");
}

#[test]
fn a_quick_hand_thins_the_upstroke_and_leaves_ink_in_the_turn_and_at_the_ends() {
    let (_dir, ds) = derived_font();
    draw_probes(&ds);
    let up_dir = (300.0, 600.0);
    let across_up = (-600.0, 300.0);
    let mid_up = (250.0, 300.0);
    // Two dozen units in from the start and the end of the upstroke.
    let len = (300.0_f64.powi(2) + 600.0_f64.powi(2)).sqrt();
    let near = |from: (f64, f64), sign: f64| {
        (
            from.0 + sign * 24.0 * up_dir.0 / len,
            from.1 + sign * 24.0 * up_dir.1 / len,
        )
    };
    let (start, end) = (near((100.0, 0.0), 1.0), near((400.0, 600.0), -1.0));
    // The bottom of the turn, measured upright.
    let turn = (200.0, 80.0);

    set_pen(&ds, &round_pen(None));
    let plain_l = outline(&ds, "l");
    let plain_u = outline(&ds, "u");
    let still_up = thickness(&plain_l, mid_up, across_up);
    let still_turn = thickness(&plain_u, turn, (0.0, 1.0));
    assert!((still_up - 80.0).abs() < 2.0, "{still_up}");
    assert!((still_turn - 80.0).abs() < 2.0, "{still_turn}");

    set_pen(&ds, &round_pen(Some(0.6)));
    let l = outline(&ds, "l");
    let u = outline(&ds, "u");
    let up = thickness(&l, mid_up, across_up);
    let bowl = thickness(&u, turn, (0.0, 1.0));
    let first = thickness(&l, start, across_up);
    let last = thickness(&l, end, across_up);
    eprintln!("upstroke {up:.1}, turn {bowl:.1}, start {first:.1}, end {last:.1}");
    assert!(up < 70.0, "the upstroke runs light: {up}");
    assert!(bowl > 85.0, "the turn is slow and heavy: {bowl}");
    assert!(bowl > up * 1.3, "turn {bowl} vs upstroke {up}");
    assert!(
        first > up * 1.2,
        "the start sets down heavier: {first} vs {up}"
    );
    assert!(last > up * 1.2, "the end lifts off heavier: {last} vs {up}");
}

#[test]
fn speed_survives_save_and_load_on_the_style_and_on_a_glyph_pen() {
    let (_dir, ds) = derived_font();
    set_pen(&ds, &round_pen(Some(0.6)));
    // Every command is a fresh process, so what it reads came from the disk.
    assert_eq!(ok(&ds, &["font", "info"])["style"]["pen"]["speed"], 0.6);
    let o_fast = outline(&ds, "o");

    let own = json!({ "shape": "ellipse", "width": 90.0, "contrast": 0.2, "speed": 0.3 });
    ok(&ds, &["glyph", "set-pen", "n", "--pen", &own.to_string()]);
    let shown = ok(&ds, &["glyph", "show", "n"])["glyph"].clone();
    assert_eq!(shown["pen"]["speed"], 0.3, "{shown}");
    assert_eq!(shown["effective_pen"]["speed"], 0.3, "{shown}");

    assert_eq!(outline(&ds, "o"), o_fast, "a drawing reads back the same");

    set_pen(&ds, &round_pen(Some(0.0)));
    assert_ne!(
        outline(&ds, "o"),
        o_fast,
        "speed 0.6 drew the o differently"
    );
}

#[test]
fn a_speed_out_of_range_is_refused_in_plain_words() {
    let (_dir, ds) = derived_font();
    let v = run(
        &ds,
        &[
            "font",
            "set-style",
            "--pen",
            &round_pen(Some(1.5)).to_string(),
        ],
    );
    assert_eq!(v["ok"], false, "{v}");
    let said = v["error"].to_string();
    assert!(said.contains("speed must be between 0"), "{said}");
}

#[test]
fn a_handwriting_brief_suggests_a_pen_with_some_speed() {
    let (_dir, ds) = derived_font();
    ok(
        &ds,
        &[
            "font",
            "set-brief",
            "Connected handwriting for letters home.",
        ],
    );
    let s = ok(&ds, &["font", "suggest"]);
    let speed = s["style"]["pen"]["speed"].as_f64().unwrap_or(0.0);
    assert!(speed > 0.2 && speed < 0.7, "{s}");
    assert!(
        s["reasons"].to_string().contains("moves like a hand"),
        "{s}"
    );
}
