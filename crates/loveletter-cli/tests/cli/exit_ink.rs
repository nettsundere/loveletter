//! CLI blackbox test: a joining letter's exit ink reaches its exit plug,
//! not just its skeleton. Some joining letters have an exit stroke that is a
//! separate bridge (or a carried stroke), which ends in a flat `butt` cut.
//! On an upstroke, a pointed pen thins the exit to a hairline. The expander
//! then drops the tip that is thinner than the pen. The exit ink used to stop
//! short of the plug that the skeleton is drawn to, and the `exit` anchor
//! dropped onto the ink instead of the plug. The exit end is now rounded, so
//! the ink really reaches the plug. The test sits below the UI layer because
//! it reads the expanded ink and the anchor off the glyph, not the
//! accessibility tree.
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

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

/// The rightmost x of a glyph's expanded ink, read off every outline
/// contour's true curve extents (not its control points).
fn ink_rightmost(glyph: &Value) -> f64 {
    let mut right = f64::NEG_INFINITY;
    for contour in glyph["outline"].as_array().unwrap() {
        for x in path_extents_x(contour["path"].as_str().unwrap()) {
            right = right.max(x);
        }
    }
    assert!(right.is_finite(), "glyph has no ink: {glyph}");
    right
}

/// The x extents of one SVG path's segments, control points excluded.
fn path_extents_x(d: &str) -> Vec<f64> {
    let mut tokens: Vec<String> = Vec::new();
    let mut number = String::new();
    for c in d.chars() {
        if c.is_ascii_alphabetic() {
            if !number.is_empty() {
                tokens.push(std::mem::take(&mut number));
            }
            tokens.push(c.to_string());
        } else if c == ',' || c.is_whitespace() {
            if !number.is_empty() {
                tokens.push(std::mem::take(&mut number));
            }
        } else {
            number.push(c);
        }
    }
    if !number.is_empty() {
        tokens.push(number);
    }
    let mut i = 0;
    let mut at = (0.0f64, 0.0f64);
    let mut start = at;
    let mut cmd = 'M';
    let mut out = Vec::new();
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
                out.extend([at.0, p.0]);
                at = p;
            }
            'Q' => {
                let c = (num(&mut i), num(&mut i));
                let p = (num(&mut i), num(&mut i));
                out.extend(quad_extent(at.0, c.0, p.0));
                at = p;
            }
            'C' => {
                let c1 = (num(&mut i), num(&mut i));
                let c2 = (num(&mut i), num(&mut i));
                let p = (num(&mut i), num(&mut i));
                out.extend(cubic_extent(at.0, c1.0, c2.0, p.0));
                at = p;
            }
            other => panic!("unexpected path command {other} in {d}"),
        }
    }
    out
}

/// The x extrema of one quadratic Bézier, endpoints included.
fn quad_extent(p0: f64, p1: f64, p2: f64) -> [f64; 3] {
    let mut xs = [p0, p2, p2];
    let denom = p0 - 2.0 * p1 + p2;
    if denom.abs() > 1e-12 {
        let t = (p0 - p1) / denom;
        if (0.0..=1.0).contains(&t) {
            let u = 1.0 - t;
            xs[2] = u * u * p0 + 2.0 * u * t * p1 + t * t * p2;
        }
    }
    xs
}

/// The x extrema of one cubic Bézier, endpoints included.
fn cubic_extent(p0: f64, p1: f64, p2: f64, p3: f64) -> Vec<f64> {
    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b = 3.0 * (p0 - 2.0 * p1 + p2);
    let c = 3.0 * (p1 - p0);
    let mut xs = vec![p0, p3];
    for t in quadratic_roots(a, b, c) {
        if (0.0..=1.0).contains(&t) {
            let u = 1.0 - t;
            xs.push(u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3);
        }
    }
    xs
}

/// The real roots of `a t^2 + b t + c` (the derivative of a cubic's x).
fn quadratic_roots(a: f64, b: f64, c: f64) -> Vec<f64> {
    if a.abs() < 1e-12 {
        return if b.abs() < 1e-12 {
            vec![]
        } else {
            vec![-c / b]
        };
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return vec![];
    }
    let sq = disc.sqrt();
    vec![(-b + sq) / (2.0 * a), (-b - sq) / (2.0 * a)]
}

/// A pointed pen that thins an upstroke exit to a hairline. This is the case
/// that used to lose the exit ink.
fn pointed_pen() -> Value {
    serde_json::json!({ "shape": "pointed", "width": 80.0, "hairline": 0.2, "shade": 0.5 })
}

/// The x of a plug at `(advance, y)` after the italic slant leans it.
fn slanted_x(metrics: &Value, advance: f64, y: f64) -> f64 {
    let italic_angle = metrics["italic_angle"].as_f64().unwrap();
    let x_height = metrics["x_height"].as_f64().unwrap();
    let t = (-italic_angle).to_radians().tan();
    advance + t * (y - x_height / 2.0)
}

/// The exit ink of every `g` form reaches its exit plug. Each form is a
/// descender that leaves at the middle through a bridge of its own. The
/// rightmost ink is at least as far right as the slanted plug, so the `exit`
/// anchor sits on the plug and not on ink that stopped short.
#[test]
fn a_joining_letter_exit_ink_reaches_the_plug() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");
    ok(
        &ds,
        &["font", "set-style", "--pen", &pointed_pen().to_string()],
    );
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let metrics = ok(&ds, &["font", "info"])["metrics"].clone();
    for form in ["g.join_out", "g.join_in_low_out", "g.join_in_high_out"] {
        let glyph = ok(&ds, &["glyph", "show", form])["glyph"].clone();
        let exit = glyph["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == "exit")
            .unwrap_or_else(|| panic!("{form} has no exit anchor"))
            .clone();
        let plug = slanted_x(
            &metrics,
            glyph["advance"].as_f64().unwrap(),
            exit["y"].as_f64().unwrap(),
        );
        // The exit anchor sits on the plug, and the ink reaches it.
        assert_eq!(exit["x"].as_f64().unwrap(), plug, "{form}");
        assert!(
            ink_rightmost(&glyph) >= plug - 0.5,
            "{form}: ink stops at {} short of the plug {plug}",
            ink_rightmost(&glyph)
        );
    }
}
