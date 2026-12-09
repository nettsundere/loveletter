//! Blackbox UI test: Font > Link Look-alikes links a Cyrillic look-alike to
//! its Latin letter, as `font link-lookalikes` does. Glyph > Parts in Glyph…
//! detaches, links, adds and removes parts as `glyph detach --part`,
//! `glyph link`, `glyph add-part` and `glyph remove-part` do, one undo step
//! each. A part that is added at a scale is listed as drawn from its
//! skeleton with the glyph's pen, as `glyph show` reports under `parts`.
//! Every step is checked against what the CLI reports for the same font.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_font::parts::PartDrawn;
use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A Latin font with the Cyrillic look-alikes added, `o` drawn, and `о`
/// drawn separately (detached), as in an older font.
fn new_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    let ds = dir.join("Demo.designspace");
    cli_ok(Some(&ds), &["font", "add-template", "cyrillic-basic"]);
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(
        Some(&ds),
        &[
            "glyph",
            "set-skeleton",
            "o",
            "--strokes",
            r#"[{"id":"bowl","role":"bowl","skeleton":"M 100 250 C 100 400 200 500 300 500 C 400 500 500 400 500 250 C 500 100 400 0 300 0 C 200 0 100 100 100 250 Z"}]"#,
        ],
    );
    cli_ok(Some(&ds), &["glyph", "detach", "o-cy"]);
    ds
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn look_alikes_and_parts_are_linked_and_built_as_the_cli_does_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let show = &["glyph", "show", "o-cy"];
    let mut steps = Vec::new();

    // `о` looks like `o`, so Link Look-alikes links it.
    steps.push(Step::ExpectCli(show, "/glyph/components", json!([])));
    steps.extend(open(ids::MENU_LINK_LOOKALIKES));
    steps.push(Step::ExpectCli(
        show,
        "/glyph/components/0/base",
        json!("o"),
    ));
    steps.push(Step::ExpectCli(show, "/glyph/strokes", json!([])));

    // The sheet lists the part. Detach gives `о` its own drawing again.
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "o-cy".into()));
    steps.extend(open(ids::MENU_GLYPH_PARTS));
    steps.push(Step::ExpectValue(
        ids::PARTS_LIST,
        ids::part_item("o", 0.0, 0.0, PartDrawn::Outline),
    ));
    steps.push(Step::Press(ids::PARTS_DETACH));
    steps.push(Step::ExpectCli(show, "/glyph/components", json!([])));
    steps.push(Step::ExpectCli(show, "/glyph/strokes/0/id", json!("bowl")));
    steps.push(Step::ExpectEnabled(ids::PARTS_REMOVE, false));
    steps.push(Step::ExpectValue(
        ids::LAST_CHANGE_LABEL,
        ids::part_line(ids::PartAction::Detached, "o", "o-cy"),
    ));

    // Link it back by hand, then add `c` as a second part, shifted to the
    // right.
    steps.push(Step::Set(ids::PARTS_GLYPH, "o".into()));
    steps.push(Step::Press(ids::PARTS_LINK));
    steps.push(Step::ExpectCli(
        show,
        "/glyph/components/0/base",
        json!("o"),
    ));
    steps.push(Step::ExpectValue(
        ids::LAST_CHANGE_LABEL,
        ids::part_line(ids::PartAction::Linked, "o", "o-cy"),
    ));
    steps.push(Step::Set(ids::PARTS_GLYPH, "c".into()));
    steps.push(Step::Set(ids::PARTS_X, "300".into()));
    steps.push(Step::Press(ids::PARTS_ADD));
    steps.push(Step::ExpectCli(
        show,
        "/glyph/components/1/base",
        json!("c"),
    ));
    steps.push(Step::ExpectCli(
        show,
        "/glyph/components/1/transform/4",
        json!(300.0),
    ));

    // Remove takes out the chosen part (`o`, first in the list). An undo by
    // an agent puts it back.
    steps.push(Step::Press(ids::PARTS_REMOVE));
    steps.push(Step::ExpectCli(
        show,
        "/glyph/components/0/base",
        json!("c"),
    ));
    steps.push(Step::CliUndoLatest);
    steps.push(Step::ExpectCli(
        show,
        "/glyph/components/0/base",
        json!("o"),
    ));
    // The app loads the agent's undo before the next part is added. The
    // last-change line reports an undo under the actor whose change it
    // takes back.
    for (platform, actor) in [(Platform::MacOs, "gui-macos"), (Platform::Linux, "gui-gtk")] {
        steps.push(Step::OnlyOn(
            platform,
            Box::new(Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::last_change_line(actor, "undo o-cy is built from c"),
            )),
        ));
    }

    // A part added at half size is drawn from its skeleton with the glyph's
    // pen. The list shows this, as `glyph show` does under `parts`.
    steps.push(Step::Set(ids::PARTS_GLYPH, "c".into()));
    steps.push(Step::Set(ids::PARTS_X, "0".into()));
    steps.push(Step::Set(ids::PARTS_SCALE, "0".into()));
    steps.push(Step::Press(ids::PARTS_ADD));
    steps.push(Step::ExpectValue(
        ids::PARTS_ERROR,
        ids::part_scale_and_turn(Ok(Some(0.0)), Ok(None)).unwrap_err(),
    ));
    steps.push(Step::Set(ids::PARTS_SCALE, "0.5".into()));
    steps.push(Step::Press(ids::PARTS_ADD));
    steps.push(Step::ExpectCli(
        show,
        "/glyph/components/2/transform/0",
        json!(0.5),
    ));
    steps.push(Step::ExpectCli(show, "/parts/2/drawn", json!("skeleton")));
    steps.push(Step::ExpectCli(show, "/parts/0/drawn", json!("outline")));
    let squeezed = ids::part_item("c", 0.0, 0.0, PartDrawn::Skeleton);
    steps.push(Step::Set(ids::PARTS_LIST, squeezed.clone()));
    steps.push(Step::ExpectValue(ids::PARTS_LIST, squeezed));
    steps.push(Step::Press(ids::PARTS_DONE));

    run(&Scenario {
        name: "parts",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // What the app left is what the CLI reports: three parts, the last one
    // scaled down and drawn from its skeleton.
    let o_cy = cli_ok(Some(&ds), &["glyph", "show", "o-cy"]);
    assert_eq!(o_cy["glyph"]["components"].as_array().unwrap().len(), 3);
    assert_eq!(o_cy["glyph"]["components"][2]["base"], "c");
    assert_eq!(o_cy["parts"][2]["drawn"], "skeleton");
}
