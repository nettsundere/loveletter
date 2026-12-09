//! Blackbox UI test: Export says how big the file is, compared with the size
//! budget typed in the sheet.
//!
//! - Over the budget, the sheet stays open. It shows the warning that
//!   `font build --budget` gives (the feature that takes the most space, with
//!   its bytes and glyphs) and what to do.
//! - Within the default budget, the sheet closes and the status line shows
//!   the size.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// The text that Export must show, built from the `size` part of the
/// `font build` reply.
fn said(size: &serde_json::Value, file: &str) -> String {
    let cause = size["cause"].as_str().map(|cause| {
        let f = size["features"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["feature"] == cause)
            .unwrap();
        (
            cause,
            f["bytes"].as_u64().unwrap(),
            usize::try_from(f["glyphs"].as_u64().unwrap()).unwrap(),
            f["share"].as_f64().unwrap(),
        )
    });
    ids::export_size_line(
        file,
        size["bytes"].as_u64().unwrap(),
        size["budget"].as_u64().unwrap(),
        cause,
    )
}

#[test]
fn export_says_the_size_and_warns_over_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    // The Latin template builds well within the default budget. The joined
    // hand, with join forms for every Vietnamese letter, grows past it
    // (690 KB), so the sheet would never close with the default budget.
    let ds = loveletter_ui_blackbox::made_font(dir.path(), "Demo", "latin-basic", &[])
        .unwrap_or_else(|e| panic!("{e:#}"));
    let cli_out = dir.path().join("cli").join("Demo.ttf");
    let roomy = cli_ok(
        Some(&ds),
        &["font", "build", "--out", cli_out.to_str().unwrap()],
    );
    assert_eq!(
        roomy["size"]["over_budget"], false,
        "the scenario's font fits the default budget: {roomy}"
    );
    // A budget of half the file's size, so the file is over it whatever the
    // template weighs.
    let budget = format!("{} KB", roomy["size"]["bytes"].as_u64().unwrap() / 2000);
    let tight = cli_ok(
        Some(&ds),
        &[
            "font",
            "build",
            "--out",
            cli_out.to_str().unwrap(),
            "--budget",
            &budget,
        ],
    );
    assert_eq!(tight["size"]["over_budget"], true, "{tight}");
    let glyphs = u16::try_from(tight["glyph_count"].as_u64().unwrap()).unwrap();
    let out = dir.path().join("exported").join("Demo.ttf");

    let scenario = Scenario {
        name: "export_size",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_EXPORT),
            Step::ExpectValue(ids::EXPORT_BUDGET, ids::export_budget_default()),
            Step::Set(ids::EXPORT_PATH, out.display().to_string()),
            Step::Set(ids::EXPORT_BUDGET, budget.clone()),
            Step::Press(ids::EXPORT_RUN),
            Step::AwaitValue(ids::EXPORT_SIZE, said(&tight["size"], "Demo.ttf")),
            Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::export_line(glyphs, "Demo.ttf")),
            Step::Press(ids::EXPORT_CANCEL),
            // The sheet refuses a budget that is not a size before it builds
            // anything.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_EXPORT),
            Step::Set(ids::EXPORT_PATH, out.display().to_string()),
            Step::Set(ids::EXPORT_BUDGET, "big".into()),
            Step::Press(ids::EXPORT_RUN),
            Step::ExpectValueContains(ids::EXPORT_ERROR, "500 KB".into()),
            // Within the default budget, the sheet closes and the status line
            // shows the size.
            Step::Set(ids::EXPORT_BUDGET, ids::export_budget_default()),
            Step::Press(ids::EXPORT_RUN),
            Step::AwaitValue(ids::STATUS_LABEL, said(&roomy["size"], "Demo.ttf")),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    // The app wrote the same file that the CLI built, so the size is the
    // same.
    assert_eq!(
        std::fs::metadata(&out).unwrap().len(),
        tight["size"]["bytes"].as_u64().unwrap()
    );
}
