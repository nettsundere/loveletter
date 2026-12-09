//! CLI blackbox test: a skeleton edit in the Regular master reaches a style
//! that overrides the glyph's drawing (with a mark of its own) but still
//! draws the same skeleton. The edit leaves alone a style that drew the
//! glyph its own way. The rule that decides which styles the edit reaches is
//! visible only here, in the `styles` part of the reply.
//!
//! A Han character composed in every style and then redrawn as strokes in the
//! Regular drops its parts in every style that composed it alike, whether the
//! parts go before the strokes or after them. A style that placed the parts
//! its own way keeps its drawing whole, and the reply names it.
//!
//! The reply's next step names the command that fits why a style kept its
//! drawing, and that command works: the family's drawing for parts placed
//! the style's own way, `glyph clear-pen` for a pen of its own, `glyph new`
//! for a glyph the style lacks, and the same change for the first style.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};

fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"))
        .path()
}

fn loveletter() -> Command {
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config_dir());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value =
        serde_json::from_slice(&out.get_output().stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

/// An empty family of Regular and Bold. `i` is a single stem. Bold gives `i`
/// a mark of its own (the dot, scaled 1.5×), so Bold draws `i` its own way
/// while its skeleton still follows Regular's.
fn family() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args([
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "none",
        ])
        .assert()
        .success();
    let ds = dir.path().join("Demo.designspace");
    ok(&ds, &["glyph", "new", "i", "--advance", "500"]);
    ok(
        &ds,
        &[
            "glyph",
            "add-stroke",
            "i",
            "--id",
            "stem",
            "--skeleton",
            "M 100 0 L 100 500",
        ],
    );
    ok(&ds, &["glyph", "new", "_mark.dot"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-anchors",
            "_mark.dot",
            "--anchors",
            r#"[{"name":"_top","x":0,"y":0}]"#,
        ],
    );
    ok(&ds, &["font", "add-style", "Bold", "--weight", "keep"]);
    // The style's own drawing: a bigger dot, only in Bold.
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "--only",
            "glyph",
            "set-components",
            "i",
            "--components",
            r#"[{"base":"_mark.dot","transform":[1.5,0,0,1.5,100,500]}]"#,
        ],
    );
    (dir, ds)
}

fn stem(ds: &Path, style: &str) -> String {
    let shown = ok(ds, &["--in-style", style, "glyph", "show", "i"]);
    shown["glyph"]["strokes"][0]["skeleton"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The command in backticks in `next` that starts with `start`, as the
/// words to run it with.
fn named_command(next: &str, start: &str) -> Vec<String> {
    let command = next
        .split('`')
        .skip(1)
        .step_by(2)
        .find(|c| c.starts_with(start))
        .unwrap_or_else(|| panic!("no `{start}` in the next step: {next}"));
    command.split_whitespace().map(str::to_owned).collect()
}

/// Run what `next` names, starting with `start`, and return its reply.
fn run_named(ds: &Path, next: &str, start: &str) -> Value {
    let words = named_command(next, start);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    ok(ds, &words)
}

#[test]
fn a_skeleton_edit_reaches_a_style_that_only_overrides_the_mark() {
    let (_dir, ds) = family();
    // Bold draws i its own way (its dot is bigger), but its skeleton is
    // still Regular's.
    assert_eq!(
        ok(&ds, &["--in-style", "Bold", "glyph", "show", "i"])["overridden"],
        true
    );
    let moved = ok(
        &ds,
        &[
            "glyph",
            "move-handle",
            "i",
            "--handle",
            "handle-stem-0",
            "--dx",
            "10",
        ],
    );
    assert_eq!(moved["styles"][0]["style"], "Bold");
    assert_eq!(moved["styles"][0]["carried"], true);
    assert_eq!(moved["styles"][0]["kept"], serde_json::json!([]));
    assert_eq!(stem(&ds, "Regular"), stem(&ds, "Bold"));
    // Bold keeps its own dot: the skeleton edit did not redraw the mark.
    let bold = ok(&ds, &["--in-style", "Bold", "glyph", "show", "i"]);
    assert_eq!(
        bold["glyph"]["components"][0]["transform"],
        serde_json::json!([1.5, 0.0, 0.0, 1.5, 100.0, 500.0])
    );
    assert_eq!(bold["overridden"], true);
}

#[test]
fn a_skeleton_edit_leaves_a_style_that_drew_the_glyph_its_own_way() {
    let (_dir, ds) = family();
    // Bold redrew the stem of i, not just its dot: its skeleton no longer
    // follows Regular's.
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "--only",
            "glyph",
            "move-handle",
            "i",
            "--handle",
            "handle-stem-0",
            "--dx",
            "40",
        ],
    );
    let bold_before = stem(&ds, "Bold");
    let again = ok(
        &ds,
        &[
            "glyph",
            "move-handle",
            "i",
            "--handle",
            "handle-stem-0",
            "--dx",
            "5",
        ],
    );
    assert_eq!(again["styles"][0]["carried"], false);
    assert_eq!(again["styles"][0]["kept"][0]["glyph"], "i");
    assert_eq!(stem(&ds, "Bold"), bold_before);
    // Bold may have drawn i its own way on purpose, so the next step offers
    // the same change there and the family's drawing.
    let next = again["next_step"].as_str().unwrap();
    assert!(
        next.contains("Run the same change with `--in-style Bold`"),
        "{next}"
    );
    run_named(&ds, next, "glyph match-family i");
    assert_eq!(stem(&ds, "Bold"), stem(&ds, "Regular"));
}

#[test]
fn a_style_with_a_pen_of_its_own_is_told_to_clear_it() {
    let (_dir, ds) = family();
    let pen = |width: u32| format!(r#"{{"shape":"round","width":{width}}}"#);
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "--only",
            "glyph",
            "set-pen",
            "i",
            "--pen",
            &pen(140),
        ],
    );
    let set = ok(&ds, &["glyph", "set-pen", "i", "--pen", &pen(60)]);
    assert_eq!(
        set["styles"][0]["kept"][0]["reason"],
        "this style gives the glyph a pen of its own"
    );
    let next = set["next_step"].as_str().unwrap();
    assert!(!next.contains("same change"), "{next}");
    run_named(&ds, next, "glyph clear-pen i");
    let bold = ok(&ds, &["--in-style", "Bold", "glyph", "show", "i"]);
    assert!(bold["glyph"]["pen"].is_null(), "{bold}");
    // Bold now follows its style's pen, and Regular still gives i a pen of
    // its own. The next pen in Regular names the same change for Bold, not
    // `clear-pen` again, which would change nothing there.
    let again = ok(&ds, &["glyph", "set-pen", "i", "--pen", &pen(80)]);
    assert_eq!(
        again["styles"][0]["kept"][0]["reason"],
        "this style draws the glyph with the style's pen"
    );
    let next = again["next_step"].as_str().unwrap();
    assert!(
        next.contains("Run the same change with `--in-style Bold`"),
        "{next}"
    );
    // Clearing the pen in Regular leaves Bold as it is: Bold has none.
    let cleared = ok(&ds, &["glyph", "clear-pen", "i"]);
    assert_eq!(cleared["styles"][0]["kept"], json!([]), "{cleared}");
    assert!(cleared.get("next_step").is_none(), "{cleared}");
}

#[test]
fn a_style_without_the_glyph_is_told_how_to_add_it() {
    let (_dir, ds) = family();
    ok(
        &ds,
        &["--in-style", "Bold", "--only", "glyph", "delete", "i"],
    );
    let moved = ok(
        &ds,
        &[
            "glyph",
            "move-handle",
            "i",
            "--handle",
            "handle-stem-0",
            "--dx",
            "10",
        ],
    );
    let next = moved["next_step"].as_str().unwrap();
    assert!(next.starts_with("Bold has no i."), "{next}");
    run_named(&ds, next, "glyph new i");
    ok(&ds, &["--in-style", "Bold", "glyph", "show", "i"]);
}

#[test]
fn the_first_style_is_told_to_take_the_same_change() {
    let (_dir, ds) = family();
    // An edit made in Bold, whose i Regular does not draw the same way. The
    // family's drawing is Regular's own, so Regular is told to take the
    // same change, never to match the family.
    let parts = r#"[{"base":"_mark.dot","transform":[2,0,0,2,100,500]}]"#;
    let set = ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "glyph",
            "set-components",
            "i",
            "--components",
            parts,
        ],
    );
    assert_eq!(set["styles"][0]["style"], "Regular", "{set}");
    let next = set["next_step"].as_str().unwrap();
    assert!(
        next.contains("Run the same change with `--in-style Regular`"),
        "{next}"
    );
    assert!(!next.contains("match-family"), "{next}");
}

/// A Han family of Regular and Bold, with 吕 (`uni5415`) composed from
/// ⿱口口 in the Regular. The composition reaches Bold, which lays the parts
/// out for its own heavier pen. So the parts sit elsewhere in Bold, although
/// both styles compose them from the same structure.
fn composed_family() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[
            &["font", "add-style", "Bold"],
            &["glyph", "compose", "uni5415", "--ids", "⿱口口"],
        ],
    )
}

/// The new drawing of 吕: one 横 across.
const HENG: &str = r#"[{"id":"heng1","role":"heng","skeleton":"M 100 500 L 900 500"}]"#;

fn drawn(ds: &Path, style: &str) -> Value {
    ok(ds, &["--in-style", style, "glyph", "show", "uni5415"])["glyph"].clone()
}

#[test]
fn a_composed_character_redrawn_as_strokes_drops_its_parts_in_every_style() {
    let (_dir, ds) = composed_family();
    let composed = drawn(&ds, "Bold");
    assert_eq!(composed["structure"], "⿱口口", "{composed}");
    assert_ne!(
        composed["components"],
        drawn(&ds, "Regular")["components"],
        "Bold lays the parts out for its own pen"
    );
    // The new strokes first. Every style keeps the parts under them, and
    // Bold now places them as the Regular does.
    let strokes = ok(
        &ds,
        &["glyph", "set-skeleton", "uni5415", "--strokes", HENG],
    );
    assert_eq!(strokes["styles"][0]["carried"], true, "{strokes}");
    assert_eq!(
        drawn(&ds, "Bold")["components"],
        drawn(&ds, "Regular")["components"]
    );
    // Dropping the parts in the Regular drops them in Bold, in the same
    // change, so Bold draws the new strokes alone.
    let dropped = ok(
        &ds,
        &["glyph", "set-components", "uni5415", "--components", "none"],
    );
    assert_eq!(dropped["styles"][0]["carried"], true, "{dropped}");
    assert_eq!(dropped["styles"][0]["kept"], json!([]), "{dropped}");
    let bold = drawn(&ds, "Bold");
    assert_eq!(bold["components"], json!([]), "{bold}");
    assert_eq!(bold["strokes"], drawn(&ds, "Regular")["strokes"]);
    let shown = ok(&ds, &["--in-style", "Bold", "glyph", "show", "uni5415"]);
    assert_eq!(shown["overridden"], false, "{shown}");
    // Undo takes both changes back in Bold too: it composes the character
    // again, laid out for its own pen.
    ok(&ds, &["undo", "--latest"]);
    ok(&ds, &["undo", "--latest"]);
    let again = drawn(&ds, "Bold");
    assert_eq!(again["structure"], composed["structure"], "{again}");
    assert_eq!(again["components"], composed["components"], "{again}");
    assert_eq!(again["strokes"], json!([]), "{again}");
}

#[test]
fn parts_dropped_before_the_new_strokes_leave_every_style_with_the_strokes_alone() {
    let (_dir, ds) = composed_family();
    let dropped = ok(
        &ds,
        &["glyph", "set-components", "uni5415", "--components", "none"],
    );
    assert_eq!(dropped["styles"][0]["carried"], true, "{dropped}");
    assert_eq!(drawn(&ds, "Bold")["components"], json!([]));
    let strokes = ok(
        &ds,
        &["glyph", "set-skeleton", "uni5415", "--strokes", HENG],
    );
    assert_eq!(strokes["styles"][0]["carried"], true, "{strokes}");
    let bold = drawn(&ds, "Bold");
    assert_eq!(bold["components"], json!([]), "{bold}");
    assert_eq!(bold["strokes"], drawn(&ds, "Regular")["strokes"]);
}

#[test]
fn a_style_that_placed_the_parts_its_own_way_keeps_its_drawing_and_is_named() {
    let (_dir, ds) = composed_family();
    // Bold moves its lower 口 down by hand, in Bold alone. The parts are now
    // Bold's own, and Bold no longer composes the character.
    let mut parts = drawn(&ds, "Bold")["components"].clone();
    let y = parts[1]["transform"][5].as_f64().unwrap();
    parts[1]["transform"][5] = json!(y - 20.0);
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "--only",
            "glyph",
            "set-components",
            "uni5415",
            "--components",
            &parts.to_string(),
        ],
    );
    let own = drawn(&ds, "Bold");
    // The Regular drops its parts. Bold keeps its own, and the reply says so.
    let dropped = ok(
        &ds,
        &["glyph", "set-components", "uni5415", "--components", "none"],
    );
    assert_eq!(dropped["styles"][0]["carried"], false, "{dropped}");
    assert_eq!(dropped["styles"][0]["kept"][0]["glyph"], "uni5415");
    // Bold most likely wants the family's drawing back, not the same edit.
    let next = dropped["next_step"].as_str().unwrap();
    assert_eq!(
        named_command(next, "glyph match-family"),
        ["glyph", "match-family", "uni5415", "--in-style", "Bold"],
        "{next}"
    );
    assert!(!next.contains("same change"), "{next}");
    // The new strokes do not land on Bold's own parts: Bold keeps its
    // drawing whole, and the reply names it again.
    let strokes = ok(
        &ds,
        &["glyph", "set-skeleton", "uni5415", "--strokes", HENG],
    );
    assert_eq!(strokes["styles"][0]["carried"], false, "{strokes}");
    assert_eq!(strokes["styles"][0]["kept"][0]["glyph"], "uni5415");
    assert_eq!(drawn(&ds, "Bold"), own);
    // The command that the reply names gives Bold the family's drawing: the
    // new strokes and no parts.
    let next = strokes["next_step"].as_str().unwrap();
    run_named(&ds, next, "glyph match-family uni5415");
    let bold = drawn(&ds, "Bold");
    assert_eq!(bold["components"], json!([]), "{bold}");
    let shown = ok(&ds, &["--in-style", "Bold", "glyph", "show", "uni5415"]);
    assert_eq!(shown["overridden"], false, "{shown}");
}

#[test]
fn one_batch_that_redraws_a_composed_character_leaves_every_style_with_the_strokes_alone() {
    let (_dir, ds) = composed_family();
    let commands = json!([
        ["glyph", "set-skeleton", "uni5415", "--strokes", HENG],
        ["glyph", "set-components", "uni5415", "--components", "none"],
    ]);
    let batch = ok(&ds, &["batch", "--commands", &commands.to_string()]);
    let bold = drawn(&ds, "Bold");
    assert_eq!(bold["components"], json!([]), "{batch}");
    assert_eq!(bold["strokes"], drawn(&ds, "Regular")["strokes"], "{batch}");
}
