//! CLI blackbox tests: `font compose --han --missing [--block <range>]
//! [--placeholders]` composes every character of a block that the font
//! lacks, parts first, in one undo step. For each character left over, it
//! says why. A part that the font lacks is drawn from a similar part that
//! the font draws (戶 from 户). A part that nothing resembles is listed up
//! front, with how many characters wait on it, and --placeholders adds it
//! as a cross. The block is kept small (U+6797–U+67A6: 林 … 枦) so the run
//! stays light.
#![allow(clippy::expect_used, clippy::unwrap_used)]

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

fn run(font: &Path, args: &[&str]) -> (bool, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.success(), v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(success && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

const RADICAL_STROKES: &str = r#"[{"id":"heng","role":"heng","skeleton":"M 100 400 L 900 400"}]"#;

/// The latin-basic template (a pen and an em) and only the named parts,
/// each drawn as one stroke.
fn parts_font(dir: &Path, parts: &[char]) -> PathBuf {
    loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Han", "--template", "latin-basic"])
        .assert()
        .success();
    let ds = dir.join("Han.designspace");
    for c in parts {
        let name = format!("uni{:04X}", u32::from(*c));
        let unicode = format!("U+{:04X}", u32::from(*c));
        ok(
            &ds,
            &[
                "glyph",
                "new",
                &name,
                "--unicode",
                &unicode,
                "--advance",
                "1000",
            ],
        );
        ok(
            &ds,
            &["glyph", "set-skeleton", &name, "--strokes", RADICAL_STROKES],
        );
    }
    ds
}

const BLOCK: &str = "U+6797..U+67A6";

fn row<'a>(r: &'a Value, ch: &str) -> Option<&'a Value> {
    r["left"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["char"] == ch)
}

fn shown(ds: &Path, name: &str) -> Option<Value> {
    let (found, v) = run(ds, &["glyph", "show", name]);
    found.then(|| v["result"]["glyph"].clone())
}

/// The block's missing characters are composed from what the font draws.
/// A part that only resembles a drawn part is drawn from it. The rest are
/// listed with the reason, and one undo takes everything back.
#[test]
fn missing_composes_the_block_and_says_why_of_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let ds = parts_font(dir.path(), &['木', '户']);

    // A dry run reports everything first and adds nothing.
    let dry = ok(
        &ds,
        &[
            "--dry-run",
            "font",
            "compose",
            "--han",
            "--missing",
            "--block",
            BLOCK,
        ],
    );
    assert_eq!(dry["block"], "U+6797–U+67A6", "{dry}");
    assert_eq!(dry["asked"], 16, "{dry}");
    // The reply says that it was a dry run, as the batch's own reply does.
    // An agent that reads `changed: 15` must not take it for a run that wrote.
    assert_eq!(dry["dry_run"], true, "{dry}");
    assert!(shown(&ds, "uni6797").is_none(), "a dry run adds nothing");
    assert!(shown(&ds, "uni6236").is_none(), "a dry run adds no part");

    let r = ok(
        &ds,
        &["font", "compose", "--han", "--missing", "--block", BLOCK],
    );
    for key in [
        "composed",
        "missing_parts",
        "to_draw",
        "stand_ins",
        "changed",
    ] {
        assert_eq!(r[key], dry[key], "the dry run said what the run did: {key}");
    }
    assert!(r["dry_run"].is_null(), "{r}");
    // 林 (⿰木木) is composed, and 枦 (⿰木戶) too: 戶 is drawn from 户,
    // the same character in another glyph.
    assert!(shown(&ds, "uni6797").unwrap()["structure"] == "⿰木木");
    assert_eq!(shown(&ds, "uni67A6").unwrap()["structure"], "⿰木戶");
    let stand_in = &r["stand_ins"][0];
    assert_eq!(stand_in["char"], "戶", "{r}");
    assert_eq!(stand_in["from"], "户", "{r}");
    assert_eq!(stand_in["kind"], "same_character", "{r}");
    assert_eq!(
        shown(&ds, "uni6236").unwrap()["components"][0]["base"],
        "uni6237",
        "戶 is built from 户, so drawing 戶 later moves 枦"
    );
    // 枚 (⿰木攵) waits on 攵, which no drawn part resembles. 攵 is listed
    // with the characters that wait on it, and 枚 is not added.
    let wanted = r["to_draw"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["char"] == "攵")
        .unwrap_or_else(|| panic!("攵 is a part to draw: {r}"));
    assert!(wanted["serves"].as_u64().unwrap() >= 1, "{r}");
    assert!(wanted["examples"].as_str().unwrap().contains('枚'), "{r}");
    assert_eq!(row(&r, "枚").unwrap()["status"], "missing_parts", "{r}");
    assert!(shown(&ds, "uni679A").is_none(), "枚 is not added");
    // 果 is whole in the structures: drawn, not composed. 枤 was whole
    // once, but the supplement decomposes it (⿰木犬). So it now waits on
    // 犬, like 枚, instead of being drawn.
    let whole = r["undecomposable"]["chars"].as_str().unwrap();
    assert!(whole.contains('果'), "{r}");
    assert_eq!(row(&r, "枤").unwrap()["status"], "missing_parts", "{r}");
    assert_eq!(row(&r, "枤").unwrap()["missing"][0]["char"], "犬", "{r}");
    assert!(
        r["hint"].as_str().unwrap().contains("--placeholders"),
        "{r}"
    );

    // One undo step for the parts and the characters together.
    let history = ok(&ds, &["history", "--limit", "1"]);
    let id = history["entries"][0]["id"].as_u64().unwrap().to_string();
    ok(&ds, &["undo", "--id", &id]);
    assert!(shown(&ds, "uni6797").is_none(), "undo takes 林 back");
    assert!(
        shown(&ds, "uni6236").is_none(),
        "undo takes the stand-in back"
    );
}

/// With --placeholders, a part that nothing resembles is added as a cross,
/// so the characters built on it compose now. A second run changes nothing.
#[test]
fn placeholders_add_the_parts_to_draw_as_crosses() {
    let dir = tempfile::tempdir().unwrap();
    let ds = parts_font(dir.path(), &['木']);
    let r = ok(
        &ds,
        &[
            "font",
            "compose",
            "--han",
            "--missing",
            "--block",
            "U+679A",
            "--placeholders",
        ],
    );
    assert_eq!(r["composed"], 1, "{r}");
    assert_eq!(r["placeholders_added"], true, "{r}");
    assert_eq!(r["to_draw"][0]["char"], "攵", "{r}");
    assert_eq!(r["to_draw"][0]["added"], true, "{r}");
    let cross = shown(&ds, "uni6535").unwrap();
    assert_eq!(cross["status"], "placeholder", "{cross}");
    assert_eq!(cross["strokes"].as_array().unwrap().len(), 2, "{cross}");
    assert!(!cross["outline"].as_array().unwrap().is_empty(), "{cross}");
    assert_eq!(shown(&ds, "uni679A").unwrap()["structure"], "⿰木攵");

    let again = ok(
        &ds,
        &[
            "font",
            "compose",
            "--han",
            "--missing",
            "--block",
            "U+679A",
            "--placeholders",
        ],
    );
    assert_eq!(again["asked"], 0, "{again}");
    assert!(again.get("changed").is_none(), "{again}");
}

/// --missing composes a block, not a list of characters, and a range must
/// parse as a range.
#[test]
fn missing_refuses_characters_and_a_bad_range() {
    let dir = tempfile::tempdir().unwrap();
    let ds = parts_font(dir.path(), &['木']);
    let (success, v) = run(&ds, &["font", "compose", "--han", "林", "--missing"]);
    assert!(!success, "{v}");
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("--block"),
        "{v}"
    );
    let (success, v) = run(
        &ds,
        &[
            "font",
            "compose",
            "--han",
            "--missing",
            "--block",
            "U+9FFF..U+4E00",
        ],
    );
    assert!(!success, "{v}");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("U+4E00..U+9FFF"),
        "{v}"
    );
}
