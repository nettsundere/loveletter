//! Blackbox UI test: Font > Pen Advice… and the button beside the editor's
//! pen give advice on the pen, the way `font pen advice` does. Both read the
//! font's own loops and joins off the main thread, and the sheet says so
//! meanwhile. The sheet then lists the problems that the current pen has and
//! the better pens, best first, each with the command that sets it. Close
//! during the reading cancels it. Apply sets the chosen pen as one undo step,
//! the same change that the command makes on a CLI twin. The app writes that
//! change off the main thread, and the sheet says so meanwhile.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// A joined hand drawn with a broad nib whose thick axis runs along its
/// joins: a pen with problems that the advice can fix.
const PEN: &str = r#"{"shape":"ellipse","width":110,"contrast":0.85,"angle_deg":50}"#;

fn cursive_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(
        dir,
        "Pen",
        "latin-cursive",
        &[
            &["glyph", "derive", "--all"],
            &["font", "set-style", "--pen", PEN],
        ],
    )
    .unwrap_or_else(|e| panic!("{e:#}"))
}

fn history_len(ds: &Path) -> usize {
    cli_ok(Some(ds), &["history"])["entries"]
        .as_array()
        .unwrap()
        .len()
}

/// Open a menu item. On Linux the item is in the popover of the primary menu.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn pen_advice_is_what_the_cli_font_pen_advice_gives() {
    let dir = tempfile::tempdir().unwrap();
    let ds = cursive_font(dir.path());
    let entries = history_len(&ds);

    // The CLI gives its advice on a twin, so the test knows the lines of the
    // sheet.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = cursive_font(twin_dir.path());
    let advice = cli_ok(Some(&twin), &["font", "pen", "advice"]);
    let problems = advice["problems"].as_u64().unwrap() as usize;
    assert!(problems > 0, "{advice}");
    let mut findings = ids::pen_advice_problems_line(problems);
    for found in advice["found"].as_array().unwrap() {
        findings.push('\n');
        findings.push_str(found["message"].as_str().unwrap());
    }
    let candidates = advice["candidates"].as_array().unwrap();
    assert!(candidates.len() >= 2, "{advice}");
    let line = |c: &Value| {
        let n = |k: &str| c[k].as_u64().unwrap() as usize;
        ids::pen_candidate_line(
            c["change"].as_str().unwrap(),
            n("problems"),
            n("closed_loops"),
            n("hairline_joins"),
            n("faint_hairlines"),
        )
    };
    let (best, second) = (&candidates[0], &candidates[1]);
    let best_width = best["pen"]["width"].as_f64().unwrap();
    let drawn_for = cli_ok(None, &["template", "show", "latin-cursive"])["frame"]["pen_width"]
        .as_f64()
        .unwrap();
    assert_ne!(
        best_width, drawn_for,
        "the advice moves the pen off the template's: {best}"
    );
    let all_lines: Vec<String> = candidates.iter().map(line).collect();

    let mut steps = Vec::new();
    // From the Font menu: the sheet says at once that it is reading. Close
    // cancels the reading and leaves the font as it was (the history below
    // holds only the change from Apply).
    steps.extend(open(ids::MENU_PEN_ADVICE));
    steps.push(Step::ExpectPresent(ids::PEN_ADVICE_SHEET));
    steps.push(Step::ExpectValue(
        ids::PEN_ADVICE_PROBLEMS,
        ids::pen_advice_reading_line().to_owned(),
    ));
    steps.push(Step::ExpectEnabled(ids::PEN_ADVICE_APPLY, false));
    steps.push(Step::Press(ids::PEN_ADVICE_CLOSE));
    // From beside the editor's pen: the whole advice. The Windows app has
    // no editor yet (item 344), so there the sheet opens from the Font menu
    // again.
    for platform in [Platform::MacOs, Platform::Linux] {
        for step in [
            Step::Set(ids::EDITOR_GLYPH_FIELD, "n".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::Press(ids::EDITOR_PEN_ADVICE),
        ] {
            steps.push(Step::OnlyOn(platform, Box::new(step)));
        }
    }
    steps.push(Step::OnlyOn(
        Platform::Windows,
        Box::new(Step::Press(ids::MENU_PEN_ADVICE)),
    ));
    steps.extend([
        Step::ExpectPresent(ids::PEN_ADVICE_SHEET),
        Step::AwaitValue(ids::PEN_ADVICE_PROBLEMS, findings),
        Step::ExpectValue(ids::PEN_ADVICE_CANDIDATES, all_lines.join("\n")),
        Step::ExpectValue(leak(ids::pen_advice_candidate(0)), line(best)),
        Step::ExpectValue(
            ids::PEN_ADVICE_COMMAND,
            best["command"].as_str().unwrap().to_owned(),
        ),
        // Choosing a row shows its command; then the test chooses the best row
        // again.
        Step::Press(leak(ids::pen_advice_candidate(1))),
        Step::ExpectValue(
            ids::PEN_ADVICE_COMMAND,
            second["command"].as_str().unwrap().to_owned(),
        ),
        Step::Press(leak(ids::pen_advice_candidate(0))),
        Step::ExpectValue(
            ids::PEN_ADVICE_COMMAND,
            best["command"].as_str().unwrap().to_owned(),
        ),
        Step::ExpectEnabled(ids::PEN_ADVICE_APPLY, true),
        // Apply writes off the main thread, because a new pen means drawing
        // every letter again. The sheet says so, and Close is disabled,
        // because a write is never stopped halfway. The app stays responsive,
        // and the sheet closes once the pen is set.
        Step::Press(ids::PEN_ADVICE_APPLY),
        Step::ExpectValue(ids::PEN_ADVICE_PROBLEMS, ids::writing_font_line()),
        Step::ExpectEnabled(ids::PEN_ADVICE_CLOSE, false),
        Step::AwaitWork(ids::PEN_ADVICE_SHEET),
        Step::ExpectCli(&["font", "info"], "/style/pen", best["pen"].clone()),
        // The new pen differs from the one that the template's skeletons were
        // drawn for. The status says so and names the review to run, as the
        // next step from `font set-style` does.
        Step::ExpectValue(
            ids::STATUS_LABEL,
            ids::pen_off_template_line_for("latin-cursive", drawn_for, best_width),
        ),
    ]);
    run(&Scenario {
        name: "pen_advice",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // The app set what the command of the candidate sets on the twin: the
    // same style, as one more change with the same name.
    let pen = serde_json::to_string(&best["pen"]).unwrap();
    cli_ok(Some(&twin), &["font", "set-style", "--pen", &pen]);
    assert_eq!(
        cli_ok(Some(&ds), &["font", "info"])["style"],
        cli_ok(Some(&twin), &["font", "info"])["style"]
    );
    assert_eq!(history_len(&ds), entries + 1);
    let newest = |font: &Path| cli_ok(Some(font), &["history"])["entries"][0]["summary"].clone();
    assert_eq!(newest(&ds), newest(&twin));
    // The CLI's advice on the font that the app left matches what the earlier
    // advice predicted for this pen.
    let after = cli_ok(Some(&ds), &["font", "pen", "advice"]);
    assert_eq!(after["problems"], best["problems"], "{after}");
}
