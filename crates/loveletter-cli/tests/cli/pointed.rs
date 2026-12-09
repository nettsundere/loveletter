//! CLI blackbox tests: a pointed pen. Its width comes from pressure, and the
//! pressure comes from the direction of travel:
//! - downstrokes swell to the full pen width;
//! - upstrokes and sideways joins stay at the hairline;
//! - the swell grows and fades along a bowl.
//!
//! Every other pen, and every font saved before the pointed pen existed,
//! draws exactly as before.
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

fn pointed(hairline: Option<f64>, shade: Option<f64>) -> Value {
    let mut pen = json!({ "shape": "pointed", "width": 80.0 });
    if let Some(h) = hairline {
        pen["hairline"] = json!(h);
    }
    if let Some(s) = shade {
        pen["shade"] = json!(s);
    }
    pen
}

/// One stroke per probe letter, with plain ends, so only the pen shapes them.
/// The stroke of `l` goes up a diagonal and comes straight down. The stroke
/// of `o` is a bowl drawn in the order of handwriting: from the top, round to the left.
fn draw_probes(font: &Path) {
    let one = |id: &str, role: &str, d: &str| {
        json!([{
            "id": id, "role": role, "skeleton": d,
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
            &one("stroke", "stem", "M 100 0 L 300 600 L 300 0"),
        ],
    );
    ok(
        font,
        &[
            "glyph",
            "set-skeleton",
            "o",
            "--strokes",
            &one(
                "bowl",
                "stem",
                "M 300 500 C 160 500 100 400 100 250 C 100 100 160 0 300 0 \
                 C 440 0 500 100 500 250 C 500 400 440 500 300 500",
            ),
        ],
    );
}

/// The edges of the outline as straight pieces, with curves cut into short lines.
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

#[test]
fn a_pointed_pen_swells_the_downstroke_and_thins_the_upstroke_of_one_letter() {
    let (_dir, ds) = derived_font();
    draw_probes(&ds);
    set_pen(&ds, &pointed(None, None));
    let l = outline(&ds, "l");
    // Halfway up the diagonal, measured across it; halfway down the stem.
    let up = thickness(&l, (200.0, 300.0), (-600.0, 200.0));
    let down = thickness(&l, (300.0, 250.0), (1.0, 0.0));
    eprintln!("upstroke {up:.1}, downstroke {down:.1}");
    assert!(
        (down - 80.0).abs() < 3.0,
        "the downstroke is the full pen: {down}"
    );
    assert!(
        (up - 28.0).abs() < 3.0,
        "the upstroke is the hairline: {up}"
    );
    assert!(down > up * 2.5, "{down} vs {up}");
}

#[test]
fn a_bowl_swells_on_its_descending_side_and_fades_round_the_turns() {
    let (_dir, ds) = derived_font();
    draw_probes(&ds);
    set_pen(&ds, &pointed(Some(0.2), Some(0.5)));
    let o = outline(&ds, "o");
    let left = thickness(&o, (100.0, 250.0), (1.0, 0.0));
    let right = thickness(&o, (500.0, 250.0), (1.0, 0.0));
    let top = thickness(&o, (300.0, 500.0), (0.0, 1.0));
    let bottom = thickness(&o, (300.0, 0.0), (0.0, 1.0));
    // Part of the way down the left side, the swell is still growing.
    let shoulder = thickness(&o, (124.0, 400.0), (1.0, -0.4));
    eprintln!(
        "left {left:.1} right {right:.1} top {top:.1} bottom {bottom:.1} shoulder {shoulder:.1}"
    );
    assert!(left > 70.0, "the way down is shaded: {left}");
    assert!(right < 25.0, "the way up is a hairline: {right}");
    assert!(top < 30.0 && bottom < 30.0, "{top} {bottom}");
    assert!(
        shoulder > top + 5.0 && shoulder < left - 5.0,
        "the swell grows, not a step: top {top}, shoulder {shoulder}, left {left}"
    );
}

#[test]
fn fonts_without_a_pointed_pen_draw_and_build_byte_for_byte_as_before() {
    let (dir, ds) = derived_font();
    let names = ["a", "e", "g", "n", "o", "s", "R"];
    let before: Vec<Value> = names.iter().map(|n| outline(&ds, n)).collect();
    let ttf = dir.path().join("before.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let built_before = std::fs::read(&ttf).unwrap();
    // The pen as it was saved, written back through this binary.
    let pen = ok(&ds, &["font", "info"])["style"]["pen"].clone();
    assert!(
        pen.get("hairline").is_none() && pen.get("shade").is_none(),
        "{pen}"
    );
    set_pen(&ds, &pen);
    let after: Vec<Value> = names.iter().map(|n| outline(&ds, n)).collect();
    assert_eq!(before, after, "not a single point moved");
    let ttf_after = dir.path().join("after.ttf");
    ok(
        &ds,
        &["font", "build", "--out", ttf_after.to_str().unwrap()],
    );
    let built_after = std::fs::read(&ttf_after).unwrap();
    assert_eq!(
        tables(&built_before),
        tables(&built_after),
        "the built font is byte-identical but for the build time"
    );
    // No file that the font saved mentions a pointed pen.
    for entry in walk(dir.path()) {
        if entry.extension().is_some_and(|e| e == "ttf") {
            continue;
        }
        let text = std::fs::read_to_string(&entry).unwrap_or_default();
        assert!(
            !text.contains("\"hairline\":") && !text.contains("\"pointed\""),
            "{}",
            entry.display()
        );
    }
    // A pointed pen with no room to press draws exactly as a round pen does.
    set_pen(
        &ds,
        &json!({ "shape": "round", "width": 80.0, "contrast": 0.0 }),
    );
    let round: Vec<Value> = names.iter().map(|n| outline(&ds, n)).collect();
    set_pen(&ds, &pointed(Some(1.0), None));
    let full: Vec<Value> = names.iter().map(|n| outline(&ds, n)).collect();
    assert_eq!(round, full, "hairline 1 never lifts the pen");
}

/// The tables of a built font by tag. In `head`, the build time and the
/// checksum that covers it are blanked out. Every other byte is as built.
fn tables(ttf: &[u8]) -> Vec<(String, Vec<u8>)> {
    let u16_at = |i: usize| usize::from(u16::from_be_bytes([ttf[i], ttf[i + 1]]));
    let u32_at =
        |i: usize| u32::from_be_bytes([ttf[i], ttf[i + 1], ttf[i + 2], ttf[i + 3]]) as usize;
    (0..u16_at(4))
        .map(|k| {
            let record = 12 + 16 * k;
            let tag = String::from_utf8_lossy(&ttf[record..record + 4]).into_owned();
            let (offset, length) = (u32_at(record + 8), u32_at(record + 12));
            let mut bytes = ttf[offset..offset + length].to_vec();
            if tag == "head" {
                // checkSumAdjustment, then created and modified.
                bytes[8..12].fill(0);
                bytes[20..36].fill(0);
            }
            (tag, bytes)
        })
        .collect()
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn a_pointed_pen_survives_save_and_load_on_the_style_and_on_a_glyph() {
    let (_dir, ds) = derived_font();
    set_pen(&ds, &pointed(Some(0.3), Some(0.7)));
    // Every command runs as a new process, so it reads everything from the disk.
    let pen = ok(&ds, &["font", "info"])["style"]["pen"].clone();
    assert_eq!(pen["shape"], "pointed", "{pen}");
    assert_eq!(pen["hairline"], 0.3, "{pen}");
    assert_eq!(pen["shade"], 0.7, "{pen}");

    let own = pointed(Some(0.15), None);
    ok(&ds, &["glyph", "set-pen", "n", "--pen", &own.to_string()]);
    let shown = ok(&ds, &["glyph", "show", "n"])["glyph"].clone();
    assert_eq!(shown["pen"]["shape"], "pointed", "{shown}");
    assert_eq!(shown["pen"]["hairline"], 0.15, "{shown}");
    assert!(
        shown["pen"].get("shade").is_none(),
        "left out stays out: {shown}"
    );
    assert_eq!(shown["effective_pen"]["hairline"], 0.15, "{shown}");

    // The pointed pen draws differently from the round pen that replaces it.
    let o_pointed = outline(&ds, "o");
    set_pen(&ds, &json!({ "shape": "round", "width": 80.0 }));
    assert_ne!(outline(&ds, "o"), o_pointed);
}

#[test]
fn a_pointed_pen_out_of_range_or_a_hairline_on_a_broad_pen_is_refused_in_plain_words() {
    let (_dir, ds) = derived_font();
    for (pen, says) in [
        (
            pointed(Some(0.0), None),
            "hairline must be between 0.05 and 1",
        ),
        (pointed(None, Some(1.5)), "shade must be between 0"),
        (
            json!({ "shape": "ellipse", "width": 80.0, "hairline": 0.2 }),
            "belong to a pointed pen",
        ),
    ] {
        let v = run(&ds, &["font", "set-style", "--pen", &pen.to_string()]);
        assert_eq!(v["ok"], false, "{v}");
        let said = v["error"].to_string();
        assert!(said.contains(says), "{said}");
    }
}

#[test]
fn a_copperplate_brief_suggests_a_pointed_pen_with_a_reason() {
    for brief in [
        "Copperplate for wedding invitations.",
        "A brush script for posters.",
        "Spencerian, like old ledgers.",
        "Calligraphy for menus.",
    ] {
        let (_dir, ds) = derived_font();
        ok(&ds, &["font", "set-brief", brief]);
        let s = ok(&ds, &["font", "suggest"]);
        assert_eq!(s["style"]["pen"]["shape"], "pointed", "{brief}: {s}");
        assert!(s["style"]["pen"]["hairline"].as_f64().is_some(), "{s}");
        assert!(
            s["reasons"].to_string().contains("pointed pen"),
            "{brief}: {s}"
        );
    }
}
