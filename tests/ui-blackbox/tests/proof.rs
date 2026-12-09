//! Blackbox UI test: Font > Proof… shows the latest proof that `loveletter
//! font proof` drew. While the sheet is open, an agent changes a glyph from
//! the CLI. The sheet then proofs again on its own. It lists exactly the
//! items that the CLI's proof of the same change names, and shows the picture
//! of what moved. A row shows its item framed on its page.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn derived(dir: &Path) -> std::path::PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-basic", &[&["glyph", "derive", "--all"]])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_proof_sheet_follows_a_change_and_names_what_moved() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived(&dir.path().join("app"));
    // The same change on a twin, proofed by the CLI alone. The result is
    // what the sheet must show.
    let twin = derived(&dir.path().join("twin"));
    let m = cli_ok(Some(&twin), &["glyph", "measure", "o"]);
    let left = (m["left_sidebearing"].as_f64().unwrap() + 40.0).to_string();
    let edit: &'static [&'static str] =
        Box::leak(vec!["glyph", "set-sidebearings", "o", "--left", leak(left)].into_boxed_slice());
    cli_ok(Some(&twin), &["font", "proof"]);
    cli_ok(Some(&twin), edit);
    let moved = cli_ok(Some(&twin), &["font", "proof"]);
    let changed = moved["changed"].as_array().unwrap();
    let pages = moved["pages"].as_array().unwrap().len();
    let rows: Vec<String> = changed
        .iter()
        .take(ids::PROOF_ROWS)
        .map(|c| {
            ids::proof_row_line(
                c["text"].as_str().unwrap(),
                c["section"].as_str().unwrap(),
                c["style"].as_str().unwrap(),
            )
        })
        .collect();
    // The first row's page at the large size, with its picture of what
    // moved, in the app's own font folder.
    let first_page = changed[0]["cells"]
        .as_array()
        .unwrap()
        .iter()
        .max_by_key(|c| c["size"].as_u64().unwrap())
        .unwrap()["page"]
        .as_str()
        .unwrap()
        .to_owned();
    let file = Path::new(&first_page).file_name().unwrap();
    let app_diff = dir
        .path()
        .join("app")
        .join(".loveletter")
        .join("proof")
        .join("diff")
        .join(file);
    // The app's font has been proofed once before, by an agent.
    cli_ok(Some(&ds), &["font", "proof"]);

    let scenario = Scenario {
        name: "proof",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_PROOF),
            Step::ExpectPresent(ids::PROOF_SHEET),
            Step::AwaitValue(
                ids::PROOF_STATUS,
                ids::proof_status_line(false, 0, pages, true),
            ),
            // An agent moves o, and the open sheet proofs again on its own.
            Step::Cli(edit),
            Step::AwaitValue(
                ids::PROOF_STATUS,
                ids::proof_status_line(false, changed.len(), pages, false),
            ),
            Step::ExpectValue(ids::PROOF_LIST, rows.join("\n")),
            // The picture shown is the CLI's first picture of what moved.
            Step::ExpectValueFromCli(ids::PROOF_PICTURE, &["font", "proof", "--last"], "/diffs/0"),
            // A pressed row shows its item framed on its page.
            Step::Press(leak(ids::proof_row(0))),
            Step::ExpectValue(ids::PROOF_PICTURE, app_diff.display().to_string()),
            Step::Press(ids::PROOF_CLOSE),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // GUI == CLI: the app's proof is the one that the CLI reads back.
    let last = cli_ok(Some(&ds), &["font", "proof", "--last"]);
    let texts = |r: &serde_json::Value| -> Vec<String> {
        r["changed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["text"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(texts(&last), texts(&moved));
    assert!(app_diff.exists());
}

#[test]
fn the_proof_sheet_proofs_against_a_built_font_and_ranks_what_differs() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived(&dir.path().join("app"));
    // The release as it shipped: the same font, built before the change.
    // The CLI alone changes the twin and compares it. The result is what the
    // sheet must show for the app's font after the same change.
    let twin = derived(&dir.path().join("twin"));
    let released = dir.path().join("Demo-Regular.ttf");
    cli_ok(
        Some(&twin),
        &["font", "build", "--out", released.to_str().unwrap()],
    );
    let m = cli_ok(Some(&twin), &["glyph", "measure", "o"]);
    let left = (m["left_sidebearing"].as_f64().unwrap() + 60.0).to_string();
    let edit: &'static [&'static str] =
        Box::leak(vec!["glyph", "set-sidebearings", "o", "--left", leak(left)].into_boxed_slice());
    let released_arg = leak(released.display().to_string());
    let against: &'static [&'static str] =
        Box::leak(vec!["font", "proof", "--against", released_arg].into_boxed_slice());
    let same = cli_ok(Some(&twin), against);
    // The plain proof before and after the change. The sheet shows it once
    // the field for the built font is empty again.
    let pages = cli_ok(Some(&twin), &["font", "proof"])["pages"]
        .as_array()
        .unwrap()
        .len();
    cli_ok(Some(&twin), edit);
    let moved = cli_ok(Some(&twin), against);
    let plain_changed = cli_ok(Some(&twin), &["font", "proof"])["changed"]
        .as_array()
        .unwrap()
        .len();
    let file = "Demo-Regular.ttf";
    let items = moved["against"]["items"].as_u64().unwrap() as usize;
    let changed = moved["changed"].as_array().unwrap();
    assert!(!changed.is_empty(), "{moved}");
    let rows: Vec<String> = changed
        .iter()
        .take(ids::PROOF_ROWS)
        .map(|c| {
            ids::proof_against_row_line(
                c["text"].as_str().unwrap(),
                c["section"].as_str().unwrap(),
                c["share"].as_f64().unwrap(),
            )
        })
        .collect();
    // The first picture of what differs, and the top row's, in the app's
    // own font folder.
    let app_diff = |path: &str| {
        dir.path()
            .join("app")
            .join(".loveletter")
            .join("proof")
            .join("against")
            .join("diff")
            .join(Path::new(path).file_name().unwrap())
            .display()
            .to_string()
    };
    let first_diff = app_diff(moved["diffs"][0].as_str().unwrap());
    let top_page = app_diff(changed[0]["page"].as_str().unwrap());

    let scenario = Scenario {
        name: "proof-against",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_PROOF),
            Step::ExpectPresent(ids::PROOF_SHEET),
            Step::AwaitValue(
                ids::PROOF_STATUS,
                ids::proof_status_line(true, 0, pages, false),
            ),
            // With the release named, the next proof compares the font with
            // it. The unchanged font differs nowhere.
            Step::Set(ids::PROOF_AGAINST_PATH, released.display().to_string()),
            Step::Press(ids::PROOF_RUN),
            Step::AwaitValue(
                ids::PROOF_STATUS,
                ids::proof_against_status_line(
                    0,
                    same["against"]["items"].as_u64().unwrap() as usize,
                    0,
                    file,
                ),
            ),
            Step::ExpectValue(ids::PROOF_LIST, String::new()),
            // An agent moves o. The open sheet proofs against the release
            // again on its own, and ranks the items that contain o first.
            Step::Cli(edit),
            Step::AwaitValue(
                ids::PROOF_STATUS,
                ids::proof_against_status_line(changed.len(), items, 0, file),
            ),
            Step::ExpectValue(ids::PROOF_LIST, rows.join("\n")),
            Step::ExpectValue(ids::PROOF_PICTURE, first_diff),
            // The top row shows its item framed on its captioned picture.
            Step::Press(leak(ids::proof_row(0))),
            Step::ExpectValue(ids::PROOF_PICTURE, top_page.clone()),
            // Once the field is empty, the next proof compares with the last proof.
            Step::Set(ids::PROOF_AGAINST_PATH, String::new()),
            Step::Press(ids::PROOF_RUN),
            Step::AwaitValue(
                ids::PROOF_STATUS,
                ids::proof_status_line(false, plain_changed, pages, false),
            ),
            Step::Press(ids::PROOF_CLOSE),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // GUI == CLI: the comparison the app drew is the one the CLI makes of
    // the same font against the same release, item for item.
    let app = cli_ok(Some(&ds), against);
    let ranked = |r: &serde_json::Value| -> Vec<(String, String)> {
        r["changed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["text"].as_str().unwrap().to_owned(),
                    format!("{:.3}", c["share"].as_f64().unwrap()),
                )
            })
            .collect()
    };
    assert_eq!(ranked(&app), ranked(&moved));
    assert!(Path::new(&top_page).exists());
}
