//! Blackbox UI test: File › Release for the Web… writes the folder that
//! `font release-web` writes, and shows a row for each style.
//!
//! The sheet takes the keyboard in its Characters field, and a screen reader
//! reads each control by words, not by its identifier. With no language and
//! no character, Release is off, and the status line says what to give. A
//! release that runs to its end fills the table with what the CLI's own plan
//! says beforehand: each style's characters, files and missing characters,
//! and under each style the face of the characters that the cut leaves out,
//! which the sheet writes when its field holds a word, as `--the-rest` does.
//! The last-change line names the folder, and Done closes the sheet. The
//! folder matches the CLI's, file for file.
//!
//! Cancel stops a running release, and a stopped release writes nothing. How
//! long a release runs depends on the machine: on a fast one it can end
//! before Cancel lands, and then Cancel, which reads Done by then, closes the
//! sheet. So the test checks what holds either way: the app keeps
//! answering, no sheet is left, and the folder is written whole or not at
//! all. Escape closes the sheet, as Cancel does.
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

#[test]
fn release_for_the_web_writes_the_folder_font_release_web_writes() {
    let dir = tempfile::tempdir().unwrap();
    let ds = made_font(
        dir.path(),
        "Demo",
        "latin-basic",
        &[&["font", "add-style", "Bold"]],
    )
    .unwrap();
    let site = dir.path().join("site");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(site.join("index.html"), "<p>Hello, «world»</p>").unwrap();
    let gui = dir.path().join("web-gui");
    let cli = dir.path().join("web-cli");
    let stopped = dir.path().join("web-stopped");
    let gui_path = gui.display().to_string();
    let stopped_path = stopped.display().to_string();
    let site_path = site.display().to_string();
    let args = |out: &Path| {
        vec![
            "font".to_owned(),
            "release-web".to_owned(),
            "--out".to_owned(),
            out.display().to_string(),
            "--languages".to_owned(),
            "en,ru".to_owned(),
            "--characters".to_owned(),
            "☺".to_owned(),
            "--characters-from".to_owned(),
            site_path.clone(),
            "--slices".to_owned(),
            "--the-rest".to_owned(),
            "rest".to_owned(),
        ]
    };
    let words = |a: &[String]| a.iter().map(String::as_str).collect::<Vec<_>>().join(" ");

    // What the sheet ticks at first: a language whose characters the font
    // draws nine in ten of. The CLI's plan counts them, so the test knows
    // which boxes start ticked.
    let mut plan_args = vec!["--dry-run".to_owned()];
    plan_args.extend(args(&gui));
    let plan_refs: Vec<&str> = plan_args.iter().map(String::as_str).collect();
    let plan = cli_ok(Some(&ds), &plan_refs);
    let ticked = |tag: &str| -> bool {
        let one = cli_ok(
            Some(&ds),
            &[
                "--dry-run",
                "font",
                "release-web",
                "--out",
                &gui_path,
                "--languages",
                tag,
            ],
        );
        let wanted = one["languages"][0]["characters"].as_u64().unwrap();
        let drawn = one["styles"][0]["characters"].as_u64().unwrap();
        drawn * 10 >= wanted * 9
    };
    let (en, ru, zh) = (ticked("en"), ticked("ru"), ticked("zh-Hans"));
    assert!(!zh, "a Latin font does not draw the Chinese set");

    let open_sheet = || {
        vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_RELEASE_WEB),
            Step::ExpectPresent(ids::RELEASE_WEB_SHEET),
        ]
    };
    let mut steps = open_sheet();
    // The keyboard starts in the Characters field, and a screen reader reads
    // every control by words.
    steps.push(Step::ExpectFocused(ids::RELEASE_WEB_CHARACTERS));
    for id in [
        ids::RELEASE_WEB_LANGUAGE_EN,
        ids::RELEASE_WEB_LANGUAGE_RU,
        ids::RELEASE_WEB_LANGUAGE_ZH_HANS,
        ids::RELEASE_WEB_CHARACTERS,
        ids::RELEASE_WEB_PAGES,
        ids::RELEASE_WEB_PATH,
        ids::RELEASE_WEB_SLICES,
        ids::RELEASE_WEB_THE_REST,
        ids::RELEASE_WEB_TABLE,
        ids::RELEASE_WEB_RUN,
        ids::RELEASE_WEB_CANCEL,
    ] {
        steps.push(Step::ExpectNotHeard(id));
    }
    // With nothing asked for, Release is off and the status line says why.
    if en {
        steps.push(Step::Press(ids::RELEASE_WEB_LANGUAGE_EN));
    }
    if ru {
        steps.push(Step::Press(ids::RELEASE_WEB_LANGUAGE_RU));
    }
    steps.extend([
        Step::ExpectEnabled(ids::RELEASE_WEB_RUN, false),
        Step::ExpectValue(
            ids::RELEASE_WEB_STATUS,
            ids::web_release::nothing_asked_line().into(),
        ),
        // English and Russian, a sign that the font does not draw, the site's
        // page, the folder and slices: what `args` gives the CLI.
        Step::Press(ids::RELEASE_WEB_LANGUAGE_EN),
        Step::Press(ids::RELEASE_WEB_LANGUAGE_RU),
        Step::Set(ids::RELEASE_WEB_CHARACTERS, "☺".into()),
        Step::Set(ids::RELEASE_WEB_PAGES, site_path.clone()),
        Step::Set(ids::RELEASE_WEB_PATH, gui_path.clone()),
        Step::Press(ids::RELEASE_WEB_SLICES),
        // A word for the face of the characters that the cut leaves out.
        Step::Set(ids::RELEASE_WEB_THE_REST, "rest".into()),
        Step::ExpectEnabled(ids::RELEASE_WEB_RUN, true),
        // Run to the end: the progress bar shows while it runs, then the
        // table shows each style's row.
        Step::Press(ids::RELEASE_WEB_RUN),
        Step::AwaitWork(ids::RELEASE_WEB_PROGRESS),
        Step::AwaitValue(
            ids::RELEASE_WEB_STATUS,
            ids::web_release::done_line(2, &gui_path),
        ),
        Step::ExpectValue(ids::RELEASE_WEB_TABLE, ids::web_release::table_value(&plan)),
        Step::ExpectValue(
            ids::LAST_CHANGE_LABEL,
            ids::web_release::last_change_line("web-gui"),
        ),
        Step::Press(ids::RELEASE_WEB_CANCEL),
        Step::ExpectGone(ids::RELEASE_WEB_SHEET),
    ]);
    // Cancel right after Release, into a folder of its own. A release that
    // still runs stops and leaves the sheet up, and Escape then closes it. A
    // release that already ended has turned Cancel into Done, which closed
    // the sheet. Either way the app answers and no sheet is left.
    steps.extend(open_sheet());
    steps.extend([
        Step::Set(ids::RELEASE_WEB_CHARACTERS, "Hello".into()),
        Step::Set(ids::RELEASE_WEB_PATH, stopped_path.clone()),
        Step::Press(ids::RELEASE_WEB_RUN),
        Step::Press(ids::RELEASE_WEB_CANCEL),
        Step::AwaitWork(ids::RELEASE_WEB_PROGRESS),
        Step::Key("escape"),
        Step::ExpectGone(ids::RELEASE_WEB_SHEET),
    ]);
    // Escape closes the sheet, as Cancel does.
    steps.extend(open_sheet());
    steps.extend([
        Step::Key("escape"),
        Step::ExpectGone(ids::RELEASE_WEB_SHEET),
    ]);
    let scenario = Scenario {
        name: "release_web",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // GUI == CLI: the same files, the same stylesheet, and the same table.
    let cli_args = args(&cli);
    let refs: Vec<&str> = cli_args.iter().map(String::as_str).collect();
    let reply = cli_ok(Some(&ds), &refs);
    assert_eq!(
        ids::web_release::table_value(&reply),
        ids::web_release::table_value(&plan),
        "{}",
        words(&cli_args)
    );
    assert_eq!(files(&gui), files(&cli));
    assert_eq!(
        files(&gui),
        [
            "Demo-Bold-base.woff2",
            "Demo-Bold-rest.woff2",
            "Demo-Regular-base.woff2",
            "Demo-Regular-rest.woff2",
            "demo.css"
        ]
    );
    assert_eq!(
        std::fs::read_to_string(gui.join("demo.css")).unwrap(),
        std::fs::read_to_string(cli.join("demo.css")).unwrap()
    );
    for name in [
        "Demo-Bold-base.woff2",
        "Demo-Bold-rest.woff2",
        "Demo-Regular-base.woff2",
        "Demo-Regular-rest.woff2",
    ] {
        let (g, c) = (
            std::fs::read(gui.join(name)).unwrap(),
            std::fs::read(cli.join(name)).unwrap(),
        );
        // The number of tables and the unpacked size; the build's date in
        // `head` can move the packed length by a byte or two.
        assert_eq!(g[..4], *b"wOF2", "{name}");
        assert_eq!(g[12..20], c[12..20], "{name}: tables and unpacked size");
    }
    for style in reply["styles"].as_array().unwrap() {
        assert!(style["missing"].as_str().unwrap().contains('☺'), "{style}");
    }

    // The release that Cancel met wrote its folder whole or not at all: the
    // files of the same release from the CLI, or nothing.
    if stopped.exists() {
        let mut same = vec![
            "font".to_owned(),
            "release-web".to_owned(),
            "--out".to_owned(),
            dir.path().join("web-same").display().to_string(),
        ];
        let tags: Vec<&str> = [("en", en), ("ru", ru), ("zh-Hans", zh)]
            .iter()
            .filter(|(_, ticked)| *ticked)
            .map(|(tag, _)| *tag)
            .collect();
        same.extend(["--characters".to_owned(), "Hello".to_owned()]);
        if !tags.is_empty() {
            same.extend(["--languages".to_owned(), tags.join(",")]);
        }
        let refs: Vec<&str> = same.iter().map(String::as_str).collect();
        cli_ok(Some(&ds), &refs);
        assert_eq!(
            files(&stopped),
            files(&dir.path().join("web-same")),
            "a release that Cancel met is written whole or not at all"
        );
    }
}
