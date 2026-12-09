//! Blackbox UI test: File › Export Web Specimen… writes the same folder
//! that `font specimen --web` writes.
//!
//! The folder holds each style's page, fonts and @font-face rule, the
//! family's page and the stylesheet. At first the sheet exports every style
//! of the family. When the sheet's Style popup picks one, it exports only
//! that style (`--style`). The last-change line names the folder, and an
//! alert offers to show it. The sheet refuses a missing folder in plain
//! words.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, made_font, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Both folders hold the same files. The pages and the stylesheet match
/// byte for byte, and the fonts have the same size.
fn same_folder(gui: &Path, cli: &Path) {
    assert_eq!(files(gui), files(cli));
    for name in files(gui) {
        let (g, c) = (gui.join(&name), cli.join(&name));
        if name.ends_with(".html") || name.ends_with(".css") {
            assert_eq!(
                std::fs::read_to_string(&g).unwrap(),
                std::fs::read_to_string(&c).unwrap(),
                "{name}"
            );
        } else if name.ends_with(".woff2") {
            // WOFF2 packs every table into one Brotli stream. The build's
            // date in `head` changes the packed length by a byte or two. So
            // the test compares the number of tables and the unpacked size.
            let (g, c) = (std::fs::read(&g).unwrap(), std::fs::read(&c).unwrap());
            assert_eq!(g[..4], *b"wOF2", "{name}");
            assert_eq!(g[12..20], c[12..20], "{name}: tables and unpacked size");
        } else {
            assert_eq!(
                std::fs::metadata(&g).unwrap().len(),
                std::fs::metadata(&c).unwrap().len(),
                "{name}"
            );
        }
    }
}

#[test]
fn export_web_specimen_writes_the_folder_font_specimen_writes() {
    let dir = tempfile::tempdir().unwrap();
    let ds = made_font(
        dir.path(),
        "Demo",
        "latin-cursive",
        &[&["font", "add-style", "Bold"]],
    )
    .unwrap();
    let gui = dir.path().join("web-gui");
    let cli = dir.path().join("web-cli");
    let gui_bold = dir.path().join("web-gui-bold");
    let cli_bold = dir.path().join("web-cli-bold");

    let open_sheet = || {
        vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_WEB_SPECIMEN),
            Step::ExpectPresent(ids::WEB_SPECIMEN_SHEET),
        ]
    };
    let mut steps = open_sheet();
    steps.extend([
        // The sheet exports every style of the family unless one is picked.
        // On macOS a popup reports its chosen item as its value.
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::ExpectValue(
                ids::WEB_SPECIMEN_STYLE,
                ids::web_specimen_every_style(2),
            )),
        ),
        Step::ExpectEnabled(ids::WEB_SPECIMEN_STYLE, true),
        // The sheet refuses an empty folder before anything is built.
        Step::Set(ids::WEB_SPECIMEN_PATH, String::new()),
        Step::Press(ids::WEB_SPECIMEN_RUN),
        Step::ExpectValueContains(ids::WEB_SPECIMEN_ERROR, "Say which folder".into()),
        Step::Set(ids::WEB_SPECIMEN_PATH, gui.display().to_string()),
        Step::Press(ids::WEB_SPECIMEN_RUN),
        // The fonts build off the main thread. The sheet closes when the
        // folder is written, and an alert offers to show it.
        Step::AwaitWork(ids::WEB_SPECIMEN_SHEET),
        Step::ExpectPresent(ids::WEB_SPECIMEN_DONE),
        Step::Press(ids::WEB_SPECIMEN_OK),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::web_specimen_line("web-gui")),
    ]);
    // Export one style: Bold alone, as `--style Bold` writes it.
    steps.extend(open_sheet());
    steps.extend([
        Step::Set(ids::WEB_SPECIMEN_STYLE, "Bold".into()),
        Step::Set(ids::WEB_SPECIMEN_PATH, gui_bold.display().to_string()),
        Step::Press(ids::WEB_SPECIMEN_RUN),
        Step::AwaitWork(ids::WEB_SPECIMEN_SHEET),
        Step::ExpectPresent(ids::WEB_SPECIMEN_DONE),
        Step::Press(ids::WEB_SPECIMEN_OK),
        Step::ExpectValue(
            ids::LAST_CHANGE_LABEL,
            ids::web_specimen_line("web-gui-bold"),
        ),
    ]);
    // Cancel closes the sheet and writes nothing.
    let cancelled = dir.path().join("web-cancelled");
    steps.extend(open_sheet());
    steps.extend([
        Step::Set(ids::WEB_SPECIMEN_PATH, cancelled.display().to_string()),
        Step::Press(ids::WEB_SPECIMEN_CANCEL),
        Step::ExpectGone(ids::WEB_SPECIMEN_SHEET),
    ]);
    let scenario = Scenario {
        name: "web_specimen",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    // The cancelled export wrote nothing.
    assert!(!cancelled.exists(), "{}", cancelled.display());

    // GUI == CLI, for the family's folder and for the folder of one style.
    let reply = cli_ok(
        Some(&ds),
        &["font", "specimen", "--web", cli.to_str().unwrap()],
    );
    assert_eq!(reply["styles"][0]["joined"], true, "{reply}");
    assert_eq!(reply["styles"][1]["weight"], 700, "{reply}");
    same_folder(&gui, &cli);
    assert_eq!(
        files(&gui),
        [
            "Demo-Bold.html",
            "Demo-Bold.ttf",
            "Demo-Bold.woff",
            "Demo-Bold.woff2",
            "Demo-Regular.html",
            "Demo-Regular.ttf",
            "Demo-Regular.woff",
            "Demo-Regular.woff2",
            "index.html",
            "specimen.css"
        ]
    );
    cli_ok(
        Some(&ds),
        &[
            "font",
            "specimen",
            "--web",
            cli_bold.to_str().unwrap(),
            "--style",
            "Bold",
        ],
    );
    same_folder(&gui_bold, &cli_bold);
    assert_eq!(
        files(&gui_bold),
        [
            "Demo-Bold.ttf",
            "Demo-Bold.woff",
            "Demo-Bold.woff2",
            "index.html",
            "specimen.css"
        ]
    );
}
