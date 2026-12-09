//! CLI blackbox tests: proportional advances. `font proportional on` gives
//! every kana and punctuation mark on the em an advance of its own:
//! - on a line, the style's sidebearing rule reads the advance off the ink;
//! - down a column, the same advance is turned a quarter turn.
//!
//! The font keeps the advance, and loveletter derives it again when the
//! glyph's drawing changes. The build writes it as `palt`, and as `vpal`
//! for vertical setting. HarfBuzz applies these only when asked to.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::{FontRef, TableProvider};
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
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A kana font, as `font new` seeds it.
fn kana(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", "kana-basic"], &[])
}

fn build(font: &Path, dir: &Path) -> PathBuf {
    let ttf = dir.join("demo.ttf");
    ok(font, &["font", "build", "--out", ttf.to_str().unwrap()]);
    ttf
}

fn gpos_features(bytes: &[u8]) -> Vec<String> {
    let font = FontRef::new(bytes).unwrap();
    let gpos = font.gpos().expect("the build carries GPOS");
    let list = gpos.feature_list().unwrap();
    list.feature_records()
        .iter()
        .map(|r| r.feature_tag().to_string())
        .collect()
}

/// `(glyph, x_advance, x_offset, y_advance, y_offset)` of a shaped text.
fn shaped(font: &Path, text: &str, vertical: bool, features: &str) -> Vec<(String, [i64; 4])> {
    let mut args = vec!["shape", text];
    if vertical {
        args.push("--vertical");
    }
    if !features.is_empty() {
        args.extend(["--features", features]);
    }
    ok(font, &args)["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            // On a line the reply leaves `y_advance` out, because it is 0.
            let n = |k: &str| g[k].as_i64().unwrap_or(0);
            (
                g["glyph"].as_str().unwrap().to_owned(),
                [n("x_advance"), n("x_offset"), n("y_advance"), n("y_offset")],
            )
        })
        .collect()
}

/// How HarfBuzz itself (`hb-shape`, where it is installed) shapes text in
/// the built font: `(glyph, [x_advance, x_offset, y_advance, y_offset])`.
fn hb_shape(
    ttf: &Path,
    text: &str,
    vertical: bool,
    features: &str,
) -> Option<Vec<(String, [i64; 4])>> {
    let mut cmd = std::process::Command::new("hb-shape");
    if vertical {
        cmd.arg("--direction=ttb");
    }
    if !features.is_empty() {
        cmd.arg(format!("--features={features}"));
    }
    let out = cmd.arg(ttf).arg(text).output().ok()?;
    if !out.status.success() {
        return None;
    }
    // [name=cluster@x_offset,y_offset+x_advance,y_advance|…]
    let text = String::from_utf8(out.stdout).ok()?;
    let body = text.trim().trim_start_matches('[').trim_end_matches(']');
    Some(
        body.split('|')
            .map(|g| {
                let (name, rest) = g.split_once('=').unwrap();
                let (_, rest) = rest.split_once('@').unwrap_or((rest, "0,0"));
                let (offset, advance) = rest.split_once('+').unwrap();
                let pair = |s: &str| -> (i64, i64) {
                    let mut it = s.split(',').map(|n| n.parse::<i64>().unwrap());
                    (it.next().unwrap_or(0), it.next().unwrap_or(0))
                };
                let (xo, yo) = pair(offset);
                let (xa, ya) = pair(advance);
                (name.to_owned(), [xa, xo, ya, yo])
            })
            .collect(),
    )
}

#[test]
fn proportional_advances_are_derived_kept_and_built_as_palt_and_vpal() {
    let dir = tempfile::tempdir().unwrap();
    let font = kana(dir.path());
    ok(&font, &["font", "vertical", "on"]);

    let on = ok(&font, &["font", "proportional", "on"]);
    assert_eq!(on["changed"], true, "{on}");
    let advances = on["advances"].as_object().unwrap();
    // Every kana and punctuation mark, and the vertical forms for a column.
    for name in [
        "uni3042",
        "uni3063",
        "uni30A2",
        "uni3002",
        "uni3002.vert",
        "uni300C.vert",
    ] {
        assert!(advances.contains_key(name), "{name}: {on}");
    }
    // The ideographic iteration mark and the space stay on the grid. A mark
    // that sits on a kana takes no room of its own.
    for name in ["uni3005", "uni3000", "uni3099"] {
        assert!(!advances.contains_key(name), "{name}: {on}");
    }
    let a = &advances["uni3042"];
    let small = &advances["uni3063"];
    let stop = &advances["uni3002"];
    // Each is narrower than the em. A small kana is narrower than a full
    // one, and the full stop is the narrowest of all.
    for p in [a, small, stop] {
        assert!(p["advance"].as_f64().unwrap() < 1000.0, "{on}");
        assert!(p["height"].as_f64().unwrap() < 1000.0, "{on}");
    }
    assert!(small["advance"].as_f64() < a["advance"].as_f64(), "{on}");
    assert!(stop["advance"].as_f64() < small["advance"].as_f64(), "{on}");

    // A second run changes nothing.
    let again = ok(&font, &["font", "proportional", "on"]);
    assert_eq!(again["changed"], false, "{again}");
    assert!(again["made"].as_array().unwrap().is_empty(), "{again}");

    // The build contains both features, off until asked for. The grid is
    // the default.
    let ttf = build(&font, dir.path());
    let features = gpos_features(&std::fs::read(&ttf).unwrap());
    assert!(features.iter().any(|f| f == "palt"), "{features:?}");
    assert!(features.iter().any(|f| f == "vpal"), "{features:?}");
    let text = "あっ。";
    let plain = shaped(&font, text, false, "");
    assert!(plain.iter().all(|(_, v)| v[0] == 1000), "{plain:?}");
    let palt = shaped(&font, text, false, "palt");
    for ((glyph, v), name) in palt.iter().zip(["uni3042", "uni3063", "uni3002"]) {
        assert_eq!(glyph, name);
        let p = &advances[name];
        assert_eq!(v[0], p["advance"].as_f64().unwrap() as i64, "{palt:?}");
        assert_eq!(v[1], p["shift"].as_f64().unwrap() as i64, "{palt:?}");
    }
    // Down a column the full stop takes its vertical form. Each glyph takes
    // its height as the advance, and moves up by its rise.
    let column = shaped(&font, text, true, "");
    let vpal = shaped(&font, text, true, "vpal");
    for (((glyph, v), (_, plain)), name) in
        vpal.iter()
            .zip(&column)
            .zip(["uni3042", "uni3063", "uni3002.vert"])
    {
        assert_eq!(glyph, name);
        let p = &advances[name];
        assert_eq!(v[2], -(p["height"].as_f64().unwrap() as i64), "{vpal:?}");
        assert_eq!(
            v[3],
            plain[3] + p["rise"].as_f64().unwrap() as i64,
            "{vpal:?}"
        );
    }
    // HarfBuzz itself sets the line and the column the same way.
    for (vertical, features, ours) in [(false, "palt", &palt), (true, "vpal", &vpal)] {
        if let Some(theirs) = hb_shape(&ttf, text, vertical, features) {
            assert_eq!(&theirs, ours, "hb-shape {features}");
        }
    }

    // The advance follows the drawing. When あ moves within its em, its
    // advance is read again in the same change, and the rule then finds
    // nothing left to do.
    ok(
        &font,
        &["glyph", "set-sidebearings", "uni3042", "--left", "200"],
    );
    let after = ok(&font, &["--dry-run", "font", "proportional", "on"]);
    assert_eq!(after["changed"], false, "{after}");
    let moved = &after["advances"]["uni3042"];
    assert_eq!(moved["advance"], a["advance"], "{after}");
    assert!(moved["shift"].as_f64() < a["shift"].as_f64(), "{after}");

    // Off removes every advance in one step, and the build contains neither
    // feature.
    let off = ok(&font, &["font", "proportional", "off"]);
    assert_eq!(off["changed"], true, "{off}");
    assert!(off["advances"].as_object().unwrap().is_empty(), "{off}");
    let features = gpos_features(&std::fs::read(build(&font, dir.path())).unwrap());
    assert!(
        !features.iter().any(|f| f == "palt" || f == "vpal"),
        "{features:?}"
    );
}
