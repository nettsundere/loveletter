//! Blackbox UI test: Font > Compare With… shows the distance table. Its
//! numbers are the numbers that `loveletter font distance` prints for the
//! same font and reference. Under the table is the proof that
//! `render text --against` draws.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_compare_sheet_shows_the_distance_the_cli_prints() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(Some(&ds), &["font", "space"]);
    // The reference is the font as built now. The test then makes the font
    // heavier, so that the table has a stem axis to show, with a lever beside it.
    let reference = dir.path().join("Reference.ttf");
    cli_ok(
        Some(&ds),
        &["font", "build", "--out", reference.to_str().unwrap()],
    );
    let mut pen = cli_ok(Some(&ds), &["font", "info"])["style"]["pen"].clone();
    pen["width"] = serde_json::json!(100.0);
    cli_ok(Some(&ds), &["font", "set-style", "--pen", &pen.to_string()]);

    let distance = cli_ok(
        Some(&ds),
        &["font", "distance", "--against", reference.to_str().unwrap()],
    );
    let lines: Vec<String> = distance["axes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            ids::distance_line(
                a["quality"].as_str().unwrap(),
                a["delta"].as_f64().unwrap(),
                a["weighted"].as_f64().unwrap(),
                a["lever"].as_str().unwrap(),
            )
        })
        .collect();
    let expected = ids::distance_value(
        &lines,
        distance["total"].as_f64().unwrap(),
        distance["characters"].as_u64().unwrap() as usize,
    );
    assert!(expected.contains("stem_weight: 0."), "{expected}");
    // The proof under the table shows the default preview text in this font
    // over the reference: the two lines that `render text --against` draws.
    let proof = cli_ok(
        Some(&ds),
        &[
            "render",
            "text",
            ids::PREVIEW_DEFAULT_TEXT,
            "--out",
            dir.path().join("proof.png").to_str().unwrap(),
            "--against",
            reference.to_str().unwrap(),
        ],
    );
    let proof_value = ids::proof_value(
        proof["layout_sha"].as_str().unwrap(),
        proof["against"]["layout_sha"].as_str().unwrap(),
    );

    let scenario = Scenario {
        name: "compare",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_COMPARE),
            Step::ExpectPresent(ids::COMPARE_SHEET),
            Step::Set(ids::COMPARE_PATH, reference.display().to_string()),
            Step::Press(ids::COMPARE_RUN),
            Step::ExpectValue(ids::COMPARE_TABLE, expected),
            Step::ExpectValue(ids::COMPARE_PROOF, proof_value),
            // The app refuses a file that is not a font in plain words, and
            // the table keeps the last comparison.
            Step::Set(
                ids::COMPARE_PATH,
                dir.path().join("nope.ttf").display().to_string(),
            ),
            Step::Press(ids::COMPARE_RUN),
            Step::ExpectValueContains(ids::COMPARE_ERROR, "Could not compare".into()),
            Step::ExpectValue(ids::COMPARE_PROOF, "-".into()),
            Step::Press(ids::COMPARE_CLOSE),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Comparing changes nothing: the font's history is as it was.
    assert_eq!(
        cli_ok(Some(&ds), &["history", "--limit", "1"])["entries"][0]["summary"],
        "set font style"
    );
}
