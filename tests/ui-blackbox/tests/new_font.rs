//! Blackbox UI test: File > New Font… asks for family, style and folder,
//! creates the font on disk, opens it, and refuses to overwrite one that is
//! already there. The CLI must see the same font afterwards.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Platform, Scenario, Step, cli_ok, run};
use loveletter_ui_ids as ids;

#[test]
fn new_font_creates_a_font_the_cli_can_open_and_refuses_to_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_str().unwrap().to_owned();
    // A new font starts as a to-do list from the template: every glyph of the
    // default template is a placeholder. The count matches the one that the
    // CLI makes in a twin.
    let twin = tempfile::tempdir().unwrap();
    loveletter_ui_blackbox::cli_ok(
        None,
        &[
            "font",
            "new",
            twin.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    )
    .unwrap();
    let n = loveletter_ui_blackbox::glyph_counts(&twin.path().join("Demo.designspace"))
        .unwrap()
        .total;
    let empty = ids::status_line(n, n, 0, 0);

    let fill_in = |steps: &mut Vec<Step>| {
        // On GNOME, New Font is in the primary menu; on macOS it is in the menu bar.
        steps.push(Step::OnlyOn(
            Platform::Linux,
            Box::new(Step::Press(ids::MENU_PRIMARY)),
        ));
        steps.push(Step::Press(ids::MENU_NEW_FONT));
        steps.push(Step::ExpectPresent(ids::NEW_FONT_SHEET));
        steps.push(Step::Set(ids::NEW_FONT_FAMILY, "Demo".into()));
        steps.push(Step::Set(ids::NEW_FONT_STYLE, "Regular".into()));
        steps.push(Step::Set(ids::NEW_FONT_FOLDER, folder.clone()));
        steps.push(Step::Press(ids::NEW_FONT_CREATE));
    };
    let mut steps = vec![Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::status_no_font().into(),
    )];
    fill_in(&mut steps);
    steps.push(Step::ExpectValue(ids::STATUS_LABEL, empty.clone()));
    // The app refuses the same font a second time; the sheet stays open and
    // says why.
    fill_in(&mut steps);
    steps.push(Step::ExpectValueContains(
        ids::NEW_FONT_ERROR,
        "already exists".into(),
    ));
    steps.push(Step::Press(ids::NEW_FONT_CANCEL));
    steps.push(Step::ExpectValue(ids::STATUS_LABEL, empty));

    let scenario = Scenario {
        name: "new_font",
        font: None,
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI opens the font that the GUI created and reports the same counts.
    let ds = dir.path().join("Demo.designspace");
    assert!(ds.exists(), "designspace written at {}", ds.display());
    let info = cli_ok(Some(&ds), &["font", "info"]).unwrap();
    assert_eq!(info["info"]["family"], "Demo");
    assert_eq!(info["info"]["style_name"], "Regular");
    assert_eq!(info["template"], "latin-basic");
    assert_eq!(
        ids::status_line(
            info["counts"]["total"].as_u64().unwrap() as usize,
            info["counts"]["placeholder"].as_u64().unwrap() as usize,
            info["counts"]["derived"].as_u64().unwrap() as usize,
            info["counts"]["designed"].as_u64().unwrap() as usize,
        ),
        ids::status_line(n, n, 0, 0)
    );
}
