//! CLI blackbox tests: `font proof`.
//!
//! The proof sets every lowercase pair and every capital before every
//! lowercase letter. It also sets the other letters and the punctuation in
//! words, for every style. It writes PNG pages at a reading size and at a
//! large size, and keeps them in the font's `.loveletter/proof/`. The next
//! proof names exactly the items that a change moved, with pictures of them.
//! A proof after no change draws nothing.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn reply(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = reply(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo"], &[&["glyph", "derive", "--all"]])
}

fn texts(report: &Value, section: &str) -> BTreeSet<String> {
    report["changed"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["section"] == section)
        .map(|c| c["text"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_proof_sets_every_pair_and_style_into_pages_at_two_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(&ds, &["font", "add-style", "Bold"]);
    let proof = ok(&ds, &["font", "proof"]);
    assert_eq!(proof["first"], true, "{proof}");
    assert!(proof["changed"].as_array().unwrap().is_empty());
    let folder = dir.path().join(".loveletter").join("proof");
    assert_eq!(Path::new(proof["folder"].as_str().unwrap()), folder);
    let pages = proof["pages"].as_array().unwrap();
    let have: BTreeSet<(String, String, u64)> = pages
        .iter()
        .map(|p| {
            (
                p["style"].as_str().unwrap().to_owned(),
                p["section"].as_str().unwrap().to_owned(),
                p["size"].as_u64().unwrap(),
            )
        })
        .collect();
    for style in ["Regular", "Bold"] {
        for section in [
            "latin-pairs",
            "latin-capitals",
            "latin-letters",
            "latin-punctuation",
        ] {
            for size in [16, 48] {
                assert!(
                    have.contains(&(style.into(), section.into(), size)),
                    "{style} {section} {size}: {have:?}"
                );
            }
        }
    }
    for page in pages {
        let path = Path::new(page["path"].as_str().unwrap());
        assert!(path.starts_with(&folder), "{}", path.display());
        let png = std::fs::read(path).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
        assert_eq!(u64::from(width), page["width"].as_u64().unwrap());
        if page["section"] == "latin-pairs" {
            assert_eq!(page["items"], 26 * 26, "every lowercase pair");
        }
    }
    // Nothing of the proof goes into the UFO.
    assert!(!dir.path().join("Demo-Regular.ufo").join("proof").exists());
}

#[test]
fn after_editing_one_glyph_the_diff_names_exactly_the_items_holding_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let first = ok(&ds, &["font", "proof"]);
    // A second proof with no change draws nothing and reports that nothing
    // moved.
    let again = ok(&ds, &["font", "proof"]);
    assert_eq!(again["first"], false);
    assert!(again["changed"].as_array().unwrap().is_empty(), "{again}");
    assert!(again["glyphs_changed"].as_array().unwrap().is_empty());
    assert_eq!(again["cells_drawn"], 0);
    assert_eq!(
        again["pages_reused"].as_u64(),
        Some(again["pages"].as_array().unwrap().len() as u64)
    );
    assert!(
        again["millis"].as_u64().unwrap() < first["millis"].as_u64().unwrap(),
        "kept pages are faster than drawn ones: {} vs {}",
        again["millis"],
        first["millis"]
    );

    let m = ok(&ds, &["glyph", "measure", "o"]);
    let left = m["left_sidebearing"].as_f64().unwrap() + 40.0;
    ok(
        &ds,
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            &left.to_string(),
        ],
    );
    let after = ok(&ds, &["font", "proof"]);
    let letters: Vec<char> = ('a'..='z').collect();
    let with_o: BTreeSet<String> = letters
        .iter()
        .flat_map(|l| letters.iter().map(move |r| format!("{l}{r}")))
        .filter(|p| p.contains('o'))
        .collect();
    assert_eq!(texts(&after, "latin-pairs"), with_o);
    let capitals: BTreeSet<String> = ('A'..='Z').map(|c| format!("{c}o")).collect();
    assert_eq!(texts(&after, "latin-capitals"), capitals);
    // Every changed item contains a glyph that changed, so nothing else
    // moved.
    for item in after["changed"].as_array().unwrap() {
        assert!(!item["glyphs"].as_array().unwrap().is_empty(), "{item}");
        assert_eq!(
            item["cells"].as_array().unwrap().len(),
            2,
            "one cell per size"
        );
    }
    assert!(
        after["glyphs_changed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["glyph"] == "o" && g["how"] == "changed")
    );
    // A picture of each changed page is on disk. Only the changed cells
    // were drawn again.
    let diffs = after["diffs"].as_array().unwrap();
    assert!(
        diffs
            .iter()
            .any(|d| d.as_str().unwrap().ends_with("Regular-latin-pairs-48.png")),
        "{diffs:?}"
    );
    for d in diffs {
        assert!(Path::new(d.as_str().unwrap()).exists());
    }
    assert!(after["cells_drawn"].as_u64().unwrap() < first["cells_drawn"].as_u64().unwrap());
    assert!(after["cells_reused"].as_u64().unwrap() > 0);
    // `--last` prints what the last change moved, even after a proof that
    // found nothing new.
    ok(&ds, &["font", "proof"]);
    let last = ok(&ds, &["font", "proof", "--last"]);
    assert_eq!(last["changed"], after["changed"]);
    assert_eq!(last["diffs"], after["diffs"]);
}

#[test]
fn the_last_proof_of_a_font_never_proofed_is_a_plain_error() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let v = reply(&ds, &["font", "proof", "--last"]);
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "not_found", "{v}");
    assert!(v["error"]["hint"].as_str().unwrap().contains("font proof"));
}

#[test]
fn against_a_built_font_the_items_holding_the_changed_letter_rank_first() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // Build the family's last release, which is the font as it was.
    let released = dir.path().join("Demo-Regular.ttf");
    ok(&ds, &["font", "build", "--out", released.to_str().unwrap()]);

    // Without a change, nothing differs. Rounding to the built font's units
    // stays under the fraction at which an item counts as changed.
    let same = ok(
        &ds,
        &["font", "proof", "--against", released.to_str().unwrap()],
    );
    let against = &same["against"];
    assert_eq!(against["style"], "Regular", "{against}");
    assert_eq!(against["labels"][0], "Demo Regular");
    assert_eq!(against["labels"][1], "Demo-Regular.ttf");
    assert!(against["items"].as_u64().unwrap() >= 26 * 26, "{against}");
    assert!(same["changed"].as_array().unwrap().is_empty(), "{same}");
    assert_eq!(against["changed_count"], 0);
    assert!(
        against["missing"].as_array().unwrap().is_empty(),
        "{against}"
    );
    assert!(same["diffs"].as_array().unwrap().is_empty(), "{same}");
    assert!(
        same["next_step"]
            .as_str()
            .unwrap()
            .contains("Nothing differs"),
        "{same}"
    );
    let folder = dir.path().join(".loveletter").join("proof").join("against");
    assert_eq!(Path::new(same["folder"].as_str().unwrap()), folder);
    for page in same["pages"].as_array().unwrap() {
        assert!(Path::new(page["path"].as_str().unwrap()).starts_with(&folder));
    }
    // The plain proof is untouched, because it has not been drawn.
    let v = reply(&ds, &["font", "proof", "--last"]);
    assert_eq!(v["ok"], false, "{v}");

    // One letter moves. The second comparison copies every cell except the
    // changed ones, and ranks the items that contain the letter first.
    let m = ok(&ds, &["glyph", "measure", "o"]);
    let left = m["left_sidebearing"].as_f64().unwrap() + 60.0;
    ok(
        &ds,
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            &left.to_string(),
        ],
    );
    let moved = ok(
        &ds,
        &["font", "proof", "--against", released.to_str().unwrap()],
    );
    assert!(moved["cells_reused"].as_u64().unwrap() > same["cells_reused"].as_u64().unwrap() / 2);
    assert!(moved["cells_drawn"].as_u64().unwrap() < same["cells_drawn"].as_u64().unwrap());
    let changed = moved["changed"].as_array().unwrap();
    assert!(!changed.is_empty(), "{moved}");
    assert_eq!(moved["against"]["changed_count"], changed.len());
    let floor = moved["against"]["floor"].as_f64().unwrap();
    assert!(moved["against"]["largest_unchanged"].as_f64().unwrap() <= floor);
    let mut last = 1.0_f64;
    for item in changed {
        let text = item["text"].as_str().unwrap();
        // Every pair and capital that differs contains o. A letter built on
        // o (ö, ø) also differs, in the letters' section.
        if item["section"] == "latin-pairs" || item["section"] == "latin-capitals" {
            assert!(text.contains('o'), "{item}");
        }
        let share = item["share"].as_f64().unwrap();
        assert!(share > floor && share <= last, "ranked top first: {item}");
        last = share;
        // Every changed item names its picture at 48 px and its cell on it.
        let page = Path::new(item["page"].as_str().unwrap());
        assert!(
            page.exists() && page.starts_with(folder.join("diff")),
            "{item}"
        );
        assert_eq!(item["cells"].as_array().unwrap().len(), 2);
        assert!(
            item["cells"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["page"] == item["page"]),
            "{item}"
        );
    }
    let pairs = texts(&moved, "latin-pairs");
    let letters: Vec<char> = ('a'..='z').collect();
    let with_o: BTreeSet<String> = letters
        .iter()
        .flat_map(|l| letters.iter().map(move |r| format!("{l}{r}")))
        .filter(|p| p.contains('o'))
        .collect();
    assert_eq!(pairs, with_o);
    assert!(
        moved["next_step"]
            .as_str()
            .unwrap()
            .contains("differs most"),
        "{moved}"
    );
    // Each page that differs has a captioned picture on disk.
    let diffs = moved["diffs"].as_array().unwrap();
    assert!(
        diffs
            .iter()
            .any(|d| d.as_str().unwrap().ends_with("Regular-latin-pairs-48.png")),
        "{diffs:?}"
    );
    for d in diffs {
        let png = std::fs::read(d.as_str().unwrap()).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }

    // `--top` keeps the items that differ most, and the reply still gives
    // the whole count.
    let top = ok(
        &ds,
        &[
            "font",
            "proof",
            "--against",
            released.to_str().unwrap(),
            "--top",
            "3",
        ],
    );
    assert_eq!(top["changed"].as_array().unwrap().len(), 3);
    assert_eq!(top["changed"][0]["text"], changed[0]["text"]);
    assert_eq!(top["against"]["changed_count"], changed.len());
    assert_eq!(top["against"]["top"], 3);
}

#[test]
fn against_a_font_with_other_letters_the_items_it_cannot_set_are_listed() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let released = dir.path().join("Demo-Regular.ttf");
    ok(&ds, &["font", "build", "--out", released.to_str().unwrap()]);
    // This font gains a letter that the release lacks. It is a Cyrillic
    // letter, so a section of its own appears. The font also loses a letter
    // that the release has.
    ok(
        &ds,
        &["glyph", "new", "a-cy", "--unicode", "а", "--advance", "500"],
    );
    ok(&ds, &["glyph", "delete", "q"]);
    let v = ok(
        &ds,
        &["font", "proof", "--against", released.to_str().unwrap()],
    );
    let against = &v["against"];
    // The items with а cannot be set in the release. The proof lists them
    // instead of refusing, and leaves them out of the ranking.
    let missing = against["missing"].as_array().unwrap();
    assert!(!missing.is_empty(), "{against}");
    for item in missing {
        assert!(item["text"].as_str().unwrap().contains('а'), "{item}");
        assert_eq!(item["characters"], serde_json::json!(["а"]), "{item}");
    }
    assert!(v["changed"].as_array().unwrap().is_empty(), "{v}");
    // The release still maps the letter that this font lost.
    assert_eq!(
        against["reference_only"],
        serde_json::json!(["q"]),
        "{against}"
    );
    assert!(
        v["next_step"]
            .as_str()
            .unwrap()
            .contains("could not be set"),
        "{v}"
    );

    // A file that is not a font is refused with the next step.
    let not_a_font = dir.path().join("nope.ttf");
    std::fs::write(&not_a_font, b"not a font").unwrap();
    let v = reply(
        &ds,
        &["font", "proof", "--against", not_a_font.to_str().unwrap()],
    );
    assert_eq!(v["ok"], false, "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .is_some_and(|m| !m.is_empty()),
        "{v}"
    );
}
