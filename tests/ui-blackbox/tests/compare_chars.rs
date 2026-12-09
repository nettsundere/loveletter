//! Blackbox UI test: Font › Compare Characters… sets every character beside
//! the same character in an installed font, most different first, as `font
//! compare` lists them. The person names the font in the fonts field and
//! presses Compare; the status line says how many characters were compared
//! with how many fonts, and the list holds the same rows that the CLI gives.
//! The installed fonts come from the folder that the scenario names
//! (`LOVELETTER_INSTALLED_FONTS`), never from this machine's own.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

const INSTALLED: &str = "LOVELETTER_INSTALLED_FONTS";

/// The CLI's `result` for `args` on `font`, with the installed fonts read
/// from `installed`.
fn cli(font: &Path, installed: &Path, args: &[&str]) -> serde_json::Value {
    let out = std::process::Command::new(loveletter_ui_blackbox::cli_binary().unwrap())
        .env(INSTALLED, installed)
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

#[test]
fn compare_characters_lists_what_the_cli_font_compare_lists() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("installed");
    std::fs::create_dir_all(&installed).unwrap();
    // The installed font: the same template drawn with its own pen.
    let alpha =
        loveletter_ui_blackbox::made_font(&dir.path().join("alpha"), "Alpha", "latin-basic", &[])
            .unwrap_or_else(|e| panic!("{e:#}"));
    let ttf = installed.join("Alpha-Regular.ttf");
    cli(
        &alpha,
        &installed,
        &["font", "build", "--out", ttf.to_str().unwrap()],
    );
    let ds = loveletter_ui_blackbox::made_font(
        &dir.path().join("demo"),
        "Demo",
        "latin-basic",
        &[&[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":130,"contrast":0.1,"angle_deg":0,"join":"round"}"#,
        ]],
    )
    .unwrap_or_else(|e| panic!("{e:#}"));

    let sheet = dir.path().join("cli.png");
    let run_cli = cli(
        &ds,
        &installed,
        &[
            "font",
            "compare",
            "--against",
            "Alpha",
            "--top",
            "48",
            "--sheet",
            sheet.to_str().unwrap(),
        ],
    );
    let lines: Vec<String> = run_cli["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            ids::compare_chars_line(
                r["char"].as_str().unwrap(),
                r["glyph"].as_str().unwrap(),
                r["reference"].as_str().unwrap(),
                r["difference"].as_f64().unwrap(),
            )
        })
        .collect();
    assert!(!lines.is_empty(), "{run_cli}");
    let status = ids::compare_chars_status(
        usize::try_from(run_cli["compared"].as_u64().unwrap()).unwrap(),
        1,
    );

    let steps = vec![
        open_menu_on_linux(),
        Step::Press(ids::MENU_COMPARE_CHARS),
        // A screen reader reads every control by words for people, never by
        // the identifier that the test finds it by.
        Step::ExpectNotHeard(ids::COMPARE_CHARS_FONTS),
        Step::ExpectNotHeard(ids::COMPARE_CHARS_SET),
        Step::ExpectNotHeard(ids::COMPARE_CHARS_RUN),
        Step::ExpectNotHeard(ids::COMPARE_CHARS_CLOSE),
        Step::Set(ids::COMPARE_CHARS_FONTS, "Alpha".into()),
        Step::Press(ids::COMPARE_CHARS_RUN),
        Step::ExpectValue(ids::COMPARE_CHARS_STATUS, status),
        Step::ExpectNotHeard(ids::COMPARE_CHARS_PICTURE),
        Step::ExpectNotHeard(ids::COMPARE_CHARS_TABLE),
        Step::ExpectValue(ids::COMPARE_CHARS_TABLE, lines.join("\n")),
        Step::Press(ids::COMPARE_CHARS_CLOSE),
    ];
    let scenario = Scenario {
        name: "compare_chars",
        font: Some(ds),
        steps,
        env: vec![(INSTALLED, installed.display().to_string())],
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
