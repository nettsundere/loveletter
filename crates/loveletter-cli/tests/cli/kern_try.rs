//! CLI blackbox test: a kern can be tried before it is set.
//!
//! `render text --kern` draws a text with trial values on top of whatever
//! the font holds, and writes nothing. `kern try` draws one pair at several
//! values side by side in one picture. It reports what the measure reads at
//! each value, and the layout that each candidate is drawn with. The apps'
//! Set Kern Pair preview names that layout. Nielsen 1 and 3: the person sees
//! the value before it is kept.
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
        .assert()
        .success();
    let v: Value =
        serde_json::from_slice(&out.get_output().stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .failure();
    let v: Value =
        serde_json::from_slice(&out.get_output().stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], false, "{v}");
    v["error"].clone()
}

fn new_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

#[test]
fn render_text_draws_trial_kerns_and_writes_nothing() {
    let (dir, ds) = new_font();
    let plain = dir.path().join("plain.png");
    let tried = dir.path().join("tried.png");
    let before = ok(&ds, &["kern", "list"])["pairs"].clone();
    let plain_sha = ok(
        &ds,
        &["render", "text", "To", "--out", plain.to_str().unwrap()],
    )["layout_sha"]
        .clone();
    let reply = ok(
        &ds,
        &[
            "render",
            "text",
            "To",
            "--out",
            tried.to_str().unwrap(),
            "--kern",
            "T o=-80",
        ],
    );
    // The reply names the trial by glyph names, and the trial changes the
    // layout.
    assert_eq!(
        reply["trial_kerns"],
        serde_json::json!([{"left": "T", "right": "o", "value": -80.0}]),
        "{reply}"
    );
    assert_ne!(reply["layout_sha"], plain_sha, "{reply}");
    assert!(
        reply["line_width"].as_f64().unwrap()
            < ok(
                &ds,
                &["render", "text", "To", "--out", plain.to_str().unwrap()]
            )["line_width"]
                .as_f64()
                .unwrap(),
        "{reply}"
    );
    // A side may be a character, and the same trial gives the same layout.
    let by_char = ok(
        &ds,
        &[
            "render",
            "text",
            "To",
            "--out",
            tried.to_str().unwrap(),
            "--kern",
            "T o=-80",
        ],
    );
    assert_eq!(by_char["layout_sha"], reply["layout_sha"], "{by_char}");
    // Nothing was written to the font.
    assert_eq!(ok(&ds, &["kern", "list"])["pairs"], before);
    let pair = ok(&ds, &["kern", "get", "T", "o"]);
    assert!(pair["value"].is_null(), "{pair}");
    // The command refuses a malformed trial in plain words and shows the
    // form to write.
    let error = fails(
        &ds,
        &[
            "render",
            "text",
            "To",
            "--out",
            tried.to_str().unwrap(),
            "--kern",
            "T o",
        ],
    );
    assert!(
        error["hint"]
            .as_str()
            .unwrap()
            .contains("--kern \"T o=-30,A V=-60\""),
        "{error}"
    );
    let error = fails(
        &ds,
        &[
            "render",
            "text",
            "To",
            "--out",
            tried.to_str().unwrap(),
            "--kern",
            "T nosuch=-30",
        ],
    );
    assert_eq!(error["code"], "not_found", "{error}");
}

#[test]
fn kern_try_draws_the_candidates_side_by_side_and_reads_each() {
    let (dir, ds) = new_font();
    ok(&ds, &["kern", "auto"]);
    let before = ok(&ds, &["kern", "list"])["pairs"].clone();
    let reply = ok(&ds, &["kern", "try", "T", "o", "--values", "-300,-60,0"]);
    // The picture is saved in the font's own folder, under its history.
    let path = PathBuf::from(reply["path"].as_str().unwrap());
    assert!(path.is_file(), "{reply}");
    assert!(
        path.starts_with(dir.path().join(".loveletter").join("kern-try")),
        "{reply}"
    );
    assert_eq!(path.file_name().unwrap(), "T-o.png");
    assert!(reply["width"].as_u64().unwrap() > reply["height"].as_u64().unwrap());
    assert_eq!(reply["text"], "To");
    let candidates = reply["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 3, "{reply}");
    // Each candidate gives its value, its place in the picture, the layout
    // that it is drawn with, and what the measure reads at that value.
    let mut last_x = -1.0;
    for (candidate, value) in candidates.iter().zip([-300.0, -60.0, 0.0]) {
        assert_eq!(candidate["value"], value, "{candidate}");
        let x = candidate["x_px"].as_f64().unwrap();
        assert!(x > last_x, "{reply}");
        last_x = x;
        assert!(
            !candidate["layout_sha"].as_str().unwrap().is_empty(),
            "{candidate}"
        );
        let white = &candidate["white"];
        assert_eq!(white["kern"], value, "{candidate}");
        for number in ["near", "near_floor", "open", "stems", "white_area", "depth"] {
            assert!(white[number].is_number(), "{candidate}: {number}");
        }
        assert_eq!(white["percentiles"].as_array().unwrap().len(), 4);
        assert_eq!(white["stems_percentiles"].as_array().unwrap().len(), 4);
    }
    // Tighter kerns show less white space. The tightest one crowds the ink,
    // and the loosest one does not.
    let near = |i: usize| candidates[i]["white"]["near"].as_f64().unwrap();
    let area = |i: usize| candidates[i]["white"]["white_area"].as_f64().unwrap();
    assert!(near(0) < near(1) && near(1) < near(2), "{reply}");
    assert!(area(0) < area(1) && area(1) < area(2), "{reply}");
    assert_eq!(candidates[0]["white"]["under_floor"], true, "{reply}");
    assert_eq!(candidates[2]["white"]["under_floor"], false, "{reply}");
    assert_eq!(candidates[0]["white"]["crowds"], true, "{reply}");
    assert_eq!(candidates[2]["white"]["crowds"], false, "{reply}");
    // The layout of a candidate is what `render text --kern` draws for it.
    let tried = dir.path().join("tried.png");
    let drawn = ok(
        &ds,
        &[
            "render",
            "text",
            "To",
            "--out",
            tried.to_str().unwrap(),
            "--kern",
            "T o=-60",
        ],
    );
    assert_eq!(drawn["layout_sha"], candidates[1]["layout_sha"], "{drawn}");
    // The reply also gives the value that the font holds and the value that
    // the measure gives.
    assert_eq!(
        reply["effective"],
        ok(&ds, &["kern", "get", "T", "o"])["effective"]
    );
    assert_eq!(
        reply["measure_gives"],
        ok(&ds, &["kern", "explain", "T", "o"])["measure"]["kern"]
    );
    assert!(reply["next"].as_str().unwrap().contains("kern set T o"));
    // Nothing was written to the font.
    assert_eq!(ok(&ds, &["kern", "list"])["pairs"], before);
    // Without `--values`, the command tries five steps of 10 around the
    // value that text shows. `--out` saves the picture where asked.
    let out = dir.path().join("try.png");
    let reply = ok(
        &ds,
        &["kern", "try", "T", "o", "--out", out.to_str().unwrap()],
    );
    assert!(out.is_file(), "{reply}");
    let effective = reply["effective"].as_f64().unwrap();
    let values: Vec<f64> = reply["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["value"].as_f64().unwrap())
        .collect();
    assert_eq!(
        values,
        [-20.0, -10.0, 0.0, 10.0, 20.0]
            .iter()
            .map(|step| effective + step)
            .collect::<Vec<f64>>(),
        "{reply}"
    );
    assert_eq!(
        reply["candidates"][2]["in_font"], true,
        "the middle candidate is what text shows: {reply}"
    );
}

#[test]
fn kern_explain_reports_the_white_as_an_area_with_a_depth() {
    let (_dir, ds) = new_font();
    let explained = ok(&ds, &["kern", "explain", "T", "o"]);
    let m = &explained["measure"];
    let area = m["white_area"].as_f64().expect("the depth-limited area");
    let depth = m["depth"].as_f64().expect("the depth it was read to");
    assert!(depth > 0.0 && area > 0.0, "{explained}");
    // The area is read deeper than the open part's cap, so it never shows
    // less white than the plain percentiles' median at rest.
    assert!(area <= 2.0 * depth, "{explained}");
}
