//! Blackbox UI test: Export writes the same TrueType file that `font build`
//! writes, hinted from the skeleton in the same way. It reports this where
//! the user is looking. Its Format menu writes the same WOFF2 that
//! `font build --out <name>.woff2` writes.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn export_writes_the_ttf_that_font_build_writes() {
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
    let out = dir.path().join("exported").join("Demo.ttf");
    let variable_out = dir.path().join("exported").join("Demo-VF.ttf");
    let cli_out = dir.path().join("cli").join("Demo.ttf");
    let woff2_out = dir.path().join("exported").join("Demo.woff2");
    let cli_woff2 = dir.path().join("cli").join("Demo.woff2");
    let woff2_title = ids::export_format_titles()[1].to_owned();
    let built = cli_ok(
        Some(&ds),
        &[
            "font",
            "build",
            "--out",
            cli_out.to_str().unwrap(),
            "--check",
        ],
    );
    let glyph_count = u16::try_from(built["glyph_count"].as_u64().unwrap()).unwrap();

    let scenario = Scenario {
        name: "export",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_EXPORT),
            Step::ExpectPresent(ids::EXPORT_SHEET),
            Step::Set(ids::EXPORT_PATH, out.display().to_string()),
            Step::Press(ids::EXPORT_RUN),
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::export_line(glyph_count, "Demo.ttf"),
            ),
            // Picking WOFF2 in the Format menu gives the path its
            // extension, and that format is what the app writes.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_EXPORT),
            Step::Set(ids::EXPORT_PATH, out.display().to_string()),
            Step::Set(ids::EXPORT_FORMAT, woff2_title.clone()),
            Step::ExpectValue(ids::EXPORT_PATH, woff2_out.display().to_string()),
            Step::Press(ids::EXPORT_RUN),
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::export_line(glyph_count, "Demo.woff2"),
            ),
            // Two masters on a weight axis export as one variable font.
            Step::Cli(&[
                "font",
                "set-axes",
                "--axes",
                r#"[{"name":"Weight","tag":"wght","minimum":400,"default":400,"maximum":700}]"#,
            ]),
            Step::Cli(&[
                "font",
                "set-master",
                "--name",
                "Bold",
                "--location",
                r#"{"Weight":700}"#,
                "--pen",
                r#"{"shape":"ellipse","width":130,"contrast":0.1}"#,
            ]),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_EXPORT),
            Step::Set(ids::EXPORT_PATH, variable_out.display().to_string()),
            Step::Press(ids::EXPORT_VARIABLE),
            Step::Press(ids::EXPORT_RUN),
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::export_variable_line(glyph_count, 1, "Demo-VF.ttf"),
            ),
            // The sheet refuses a place that cannot be written, in plain
            // words. The place is inside the file that was just written,
            // and no one can turn that file into a folder. A missing folder
            // at the root would not work: it is writable when the tests run
            // as root, as they do in the Linux container.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_EXPORT),
            Step::Set(ids::EXPORT_PATH, out.join("Demo.ttf").display().to_string()),
            Step::Press(ids::EXPORT_RUN),
            Step::ExpectValueContains(ids::EXPORT_ERROR, "Could not export".into()),
            // No path at all is refused before anything is built.
            Step::Set(ids::EXPORT_PATH, String::new()),
            Step::Press(ids::EXPORT_RUN),
            Step::ExpectValueContains(ids::EXPORT_ERROR, "Say where".into()),
            Step::Press(ids::EXPORT_CANCEL),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    assert!(out.exists(), "the app wrote {}", out.display());
    let exported = std::fs::read(&out).unwrap();
    let from_cli = std::fs::read(&cli_out).unwrap();
    assert_eq!(&exported[..4], &[0, 1, 0, 0]);
    assert_eq!(exported.len(), from_cli.len(), "same font, same size");
    // Hinted from the skeleton, as `font build` hints it. The table
    // directory names the font program, and the reply reported it.
    assert_eq!(built["hinting"]["hinted"], true, "{built}");
    let tables = usize::from(u16::from_be_bytes([exported[4], exported[5]]));
    let directory = &exported[12..12 + 16 * tables];
    for tag in [b"fpgm", b"prep", b"cvt ", b"gasp"] {
        assert!(
            directory.chunks(16).any(|r| &r[..4] == tag),
            "the exported font has {}",
            String::from_utf8_lossy(tag)
        );
    }
    // The WOFF2 is the one that `font build` writes: the same tables, which
    // unpack to the same TrueType size.
    let woff2 = std::fs::read(&woff2_out).unwrap();
    let built_woff2 = cli_ok(
        Some(&ds),
        &["font", "build", "--out", cli_woff2.to_str().unwrap()],
    );
    assert_eq!(built_woff2["format"], "woff2", "{built_woff2}");
    let from_cli = std::fs::read(&cli_woff2).unwrap();
    assert_eq!(&woff2[..4], b"wOF2");
    assert_eq!(woff2[12..20], from_cli[12..20], "tables and unpacked size");
    assert!(variable_out.exists(), "the app wrote the variable font");
    let vf = cli_ok(
        Some(&ds),
        &[
            "font",
            "build",
            "--out",
            dir.path().join("cli-vf.ttf").to_str().unwrap(),
            "--variable",
        ],
    );
    assert_eq!(vf["axes"], 1);
}
