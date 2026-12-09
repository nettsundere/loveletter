//! Blackbox UI test: Font › More Commands… runs a command that has no
//! control of its own, from a form drawn from the arguments that `schema`
//! lists, and shows its reply in the platform's own widgets. The reply shows
//! what the CLI replies. A command that changes the font is one change that
//! Undo takes back, Preview saves nothing, and the keyboard reaches every
//! step: the first field, Return to run, Esc to close. A filled field greys
//! out the fields that it rules out and says why, and a field that needs
//! another is refused before the command runs.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use loveletter_ui_ids::command_sheet::{CommandForm, served_forms};
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-basic", &[]).unwrap()
}

/// The form that the sheet draws for `command`, from the CLI's own schema.
fn form(command: &str) -> CommandForm {
    served_forms(&cli_ok(None, &["schema"]))
        .into_iter()
        .find(|f| f.command == command)
        .unwrap_or_else(|| panic!("the sheet does not serve {command}"))
}

/// Font › More Commands…, then the command: on macOS from the sheet's menu,
/// by the first sentence of its description; on Linux and on Windows from
/// its row in the sheet's list, which opens the command's page.
fn open(command: &str) -> Vec<Step> {
    let form = form(command);
    vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_MORE_COMMANDS),
        Step::ExpectPresent(ids::COMMAND_SHEET),
        // A screen reader names the list of commands in words.
        Step::ExpectNotHeard(ids::COMMAND_SHEET_COMMAND),
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::Set(ids::COMMAND_SHEET_COMMAND, form.title.clone())),
        ),
        Step::OnlyOn(
            Platform::Linux,
            Box::new(Step::Press(leak(
                ids::command_sheet::command_sheet_command_row(command),
            ))),
        ),
        Step::OnlyOn(
            Platform::Windows,
            Box::new(Step::Press(leak(
                ids::command_sheet::command_sheet_command_row(command),
            ))),
        ),
        Step::ExpectValue(ids::COMMAND_SHEET_NAME, format!("loveletter {command}")),
    ]
}

#[test]
fn the_sheet_shows_what_font_info_replies() {
    let dir = tempfile::tempdir().unwrap();
    let ds = font(dir.path());
    let row = |path: &str| leak(ids::command_sheet::command_sheet_reply_row(path));
    let mut steps = open("font info");
    steps.extend([
        // A command that changes nothing has nothing to preview.
        Step::ExpectGone(ids::COMMAND_SHEET_PREVIEW),
        Step::Press(ids::COMMAND_SHEET_RUN),
        Step::AwaitWork(ids::COMMAND_SHEET_PROGRESS),
        Step::ExpectValue(
            ids::COMMAND_SHEET_STATUS,
            "Ran loveletter font info.".into(),
        ),
        // The reply's rows show what the CLI replies for the same font.
        Step::ExpectValueFromCli(row("info.family"), &["font", "info"], "/info/family"),
        Step::ExpectValueFromCli(row("metrics.upm"), &["font", "info"], "/metrics/upm"),
        Step::ExpectValueFromCli(
            row("metrics.x_height"),
            &["font", "info"],
            "/metrics/x_height",
        ),
        Step::ExpectValueFromCli(row("counts.total"), &["font", "info"], "/counts/total"),
        Step::ExpectValueFromCli(row("template"), &["font", "info"], "/template"),
        // A screen reader reads the controls by words, never by their ids.
        Step::ExpectNotHeard(ids::COMMAND_SHEET_RUN),
        Step::ExpectNotHeard(ids::COMMAND_SHEET_CLOSE),
        Step::ExpectNotHeard(row("info.family")),
        Step::Press(ids::COMMAND_SHEET_CLOSE),
        Step::ExpectGone(ids::COMMAND_SHEET),
    ]);
    // A filled field greys out the fields that the command refuses with
    // it, and a screen reader hears why. `font join style --reset` reads the
    // style again, so it takes none of the heights.
    let field = |id: &str| leak(ids::command_sheet::command_sheet_field(id));
    let reason = |by: &str| format!("Not with {by}: the command takes one or the other.");
    steps.extend(open("font join style"));
    steps.extend([
        Step::ExpectEnabled(field("reset"), true),
        Step::Set(field("low"), "120".into()),
        Step::ExpectEnabled(field("reset"), false),
        Step::ExpectHeard(field("reset"), reason("Low")),
        // Clearing the field brings the other back.
        Step::Set(field("low"), String::new()),
        Step::ExpectEnabled(field("reset"), true),
        // A check box rules out the fields as well.
        Step::OnlyOn(Platform::MacOs, Box::new(Step::Press(field("reset")))),
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::ExpectEnabled(field("low"), false)),
        ),
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::ExpectHeard(field("low"), reason("Reset"))),
        ),
        Step::Press(ids::COMMAND_SHEET_CLOSE),
        Step::ExpectGone(ids::COMMAND_SHEET),
    ]);
    // A field that needs another is refused before the command runs, with
    // the keyboard put in the field to fill in.
    steps.extend(open("glyph position-form"));
    steps.extend([
        Step::Set(field("name"), "a".into()),
        Step::Set(field("of"), "o".into()),
        Step::ExpectEnabled(field("clear"), false),
        Step::Press(ids::COMMAND_SHEET_RUN),
        Step::ExpectValue(
            ids::COMMAND_SHEET_ERROR,
            "Base needs Position as well.".into(),
        ),
        Step::ExpectFocused(field("position")),
        Step::Press(ids::COMMAND_SHEET_CLOSE),
        Step::ExpectGone(ids::COMMAND_SHEET),
        // Nothing ran, so the glyph is no glyph's form.
        Step::ExpectCli(&["glyph", "show", "a"], "/glyph/position_form", Value::Null),
    ]);
    let scenario = Scenario {
        name: "command_sheet_font_info",
        font: Some(ds),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}

#[test]
fn a_command_from_the_sheet_is_one_change_that_undo_takes_back() {
    let dir = tempfile::tempdir().unwrap();
    let ds = font(dir.path());
    let components = ids::command_sheet::command_sheet_field("components");
    let components = leak(components);
    let glyph = leak(ids::command_sheet::command_sheet_field("name"));
    let parts = json!([{"base": "o", "transform": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]}]).to_string();
    let before = cli_ok(Some(&ds), &["glyph", "show", "a"])["glyph"]["components"].clone();
    assert_eq!(before, json!([]));

    let mut steps = vec![Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into())];
    steps.extend(open("glyph set-components"));
    steps.extend([
        // The glyph field starts with the glyph in view, and the keyboard
        // starts in it.
        Step::ExpectValue(glyph, "a".into()),
        Step::ExpectFocused(glyph),
        Step::ExpectNotHeard(glyph),
        Step::ExpectNotHeard(components),
        // Broken JSON is refused before it runs, and the keyboard goes to
        // the field to fix.
        Step::Set(components, "[{".into()),
        Step::Press(ids::COMMAND_SHEET_RUN),
        Step::ExpectValueContains(ids::COMMAND_SHEET_ERROR, "Components is not JSON".into()),
        Step::ExpectFocused(components),
        // Preview shows the reply and saves nothing.
        Step::Set(components, parts.clone()),
        Step::Press(ids::COMMAND_SHEET_PREVIEW),
        Step::AwaitWork(ids::COMMAND_SHEET_PROGRESS),
        Step::ExpectValueContains(ids::COMMAND_SHEET_STATUS, "Nothing was saved".into()),
        Step::ExpectCli(&["glyph", "show", "a"], "/glyph/components", json!([])),
        // Return runs it.
        Step::Focus(components),
        Step::Key("return"),
        Step::AwaitWork(ids::COMMAND_SHEET_PROGRESS),
        Step::ExpectValueContains(
            ids::COMMAND_SHEET_STATUS,
            "Ran loveletter glyph set-components a --components".into(),
        ),
        Step::ExpectCli(
            &["glyph", "show", "a"],
            "/glyph/components/0/base",
            json!("o"),
        ),
        // Esc closes the sheet. On Linux the first Esc goes back to the list
        // of commands, as a GNOME dialog with pages does, and the second
        // closes it.
        Step::Key("escape"),
        Step::OnlyOn(
            Platform::Linux,
            Box::new(Step::ExpectGone(ids::COMMAND_SHEET_NAME)),
        ),
        Step::OnlyOn(Platform::Linux, Box::new(Step::Key("escape"))),
        Step::ExpectGone(ids::COMMAND_SHEET),
        // One Undo takes the whole command back.
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_UNDO),
        Step::ExpectCli(&["glyph", "show", "a"], "/glyph/components", json!([])),
    ]);
    let scenario = Scenario {
        name: "command_sheet_changes_the_font",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    // The command and its undo are both in the history, by the app's actor.
    let history = cli_ok(Some(&ds), &["history"]);
    let entries = history["entries"].as_array().unwrap();
    assert!(
        entries
            .iter()
            .any(|e| e["actor"] == loveletter_ui_blackbox::gui_actor() && e["applied"] == false),
        "{history}"
    );
}

/// Font › More Commands… also lists `font redraw`, which has a menu item of
/// its own: the form offers what the menu item cannot. Preview is the dry
/// run. It shows a row for each glyph that would change and the sheet of
/// those glyphs before and after, and it leaves the font as it was.
#[test]
fn the_preview_of_a_redraw_shows_what_would_change() {
    let dir = tempfile::tempdir().unwrap();
    let ds = loveletter_ui_blackbox::made_font(
        dir.path(),
        "Demo",
        "latin-basic",
        &[&["glyph", "derive", "--all"]],
    )
    .unwrap();
    // The outline of l as an older engine might have left it: a square,
    // unlike what its strokes draw.
    let file = std::fs::read_dir(dir.path().join("Demo-Regular.ufo/glyphs"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| std::fs::read_to_string(p).is_ok_and(|t| t.contains(r#"<glyph name="l""#)))
        .expect("the file of l");
    let text = std::fs::read_to_string(&file).unwrap();
    let (start, end) = (
        text.find("<outline>").unwrap(),
        text.find("</outline>").unwrap() + "</outline>".len(),
    );
    let square = r#"<outline><contour><point x="0" y="0" type="line"/><point x="0" y="100" type="line"/><point x="100" y="100" type="line"/><point x="100" y="0" type="line"/></contour></outline>"#;
    std::fs::write(&file, format!("{}{square}{}", &text[..start], &text[end..])).unwrap();
    let stored = std::fs::read(&file).unwrap();

    let sheet = dir.path().join("redraw.png");
    let row = |path: &str| leak(ids::command_sheet::command_sheet_reply_row(path));
    let table = leak(ids::command_sheet::command_sheet_reply_table("changed"));
    let picture = leak(ids::command_sheet::command_sheet_reply_picture(
        "sheet.path",
    ));
    let field = leak(ids::command_sheet::command_sheet_field("sheet"));
    let mut steps = open("font redraw");
    steps.extend([
        Step::Set(field, sheet.to_str().unwrap().to_owned()),
        Step::Press(ids::COMMAND_SHEET_PREVIEW),
        Step::AwaitWork(ids::COMMAND_SHEET_PROGRESS),
        Step::ExpectValueContains(ids::COMMAND_SHEET_STATUS, "Nothing was saved".into()),
        // The reply's rows show what the CLI's dry run replies.
        Step::ExpectValueFromCli(row("drawn"), &["--dry-run", "font", "redraw"], "/drawn"),
        Step::ExpectValueFromCli(row("engine"), &["--dry-run", "font", "redraw"], "/engine"),
        // The changed glyphs are a table, and the sheet is a picture that a
        // screen reader names in words.
        Step::ExpectPresent(table),
        Step::ExpectPresent(picture),
        Step::ExpectNotHeard(picture),
        Step::Press(ids::COMMAND_SHEET_CLOSE),
        Step::ExpectGone(ids::COMMAND_SHEET),
    ]);
    let scenario = Scenario {
        name: "command_sheet_previews_a_redraw",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    // The preview wrote the sheet and left the font as it was.
    let png = std::fs::read(&sheet).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(std::fs::read(&file).unwrap(), stored);
    let dry = cli_ok(Some(&ds), &["--dry-run", "font", "redraw"]);
    assert_eq!(dry["changed"][0]["glyph"], "l", "{dry}");
}
