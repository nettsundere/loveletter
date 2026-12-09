//! CLI blackbox tests: glyphs built from other glyphs.
//! - A look-alike (`о` of `o`) is its Latin letter placed whole, and it
//!   updates with every change to that letter.
//! - `font link-lookalikes` links the look-alikes that are drawn alike and
//!   lists the rest.
//! - `glyph link`, `glyph detach`, `glyph add-part` and `glyph remove-part`
//!   build a glyph from parts and take it apart, each as one undo step.
//!
//! The CLI is its own public surface for agents. So every command has its
//! happy path here, its refusals with a next step, and an undo round trip.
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

fn fails(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(!success && v["ok"] == false, "{args:?}: {v}");
    v["error"].clone()
}

/// A Latin font with the Cyrillic template added, as a designer would set
/// one up.
fn latin_and_cyrillic() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "latin-basic",
        ],
        &[&["font", "add-template", "cyrillic-basic"]],
    )
}

fn glyph(font: &Path, name: &str) -> Value {
    ok(font, &["glyph", "show", name])["glyph"].clone()
}

/// Undo the latest change, named by its id from `history`.
fn undo_latest(font: &Path) -> Value {
    let history = ok(font, &["history"]);
    let id = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string();
    ok(font, &["undo", "--id", &id])
}

fn applied_changes(font: &Path) -> usize {
    ok(font, &["history"])["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["applied"] == true)
        .count()
}

const BOWL: &str = r#"[{"id":"bowl","role":"bowl","skeleton":"M 100 250 C 100 400 200 500 300 500 C 400 500 500 400 500 250 C 500 100 400 0 300 0 C 200 0 100 100 100 250 Z"}]"#;
const STEM: &str = r#"[{"id":"stem","role":"stem","skeleton":"M 150 0 L 150 500"}]"#;

#[test]
fn a_look_alike_is_its_letter_placed_whole_and_follows_it() {
    let (_dir, ds) = latin_and_cyrillic();

    // The template creates a twin as its Latin letter, not as a copy of
    // strokes.
    let o_cy = glyph(&ds, "o-cy");
    assert_eq!(o_cy["unicodes"], serde_json::json!(["о"]), "{o_cy}");
    assert_eq!(o_cy["strokes"], serde_json::json!([]), "{o_cy}");
    assert_eq!(o_cy["components"][0]["base"], "o", "{o_cy}");
    // A `same_as` that only gives a drawing to start from stays a copy.
    assert!(
        !glyph(&ds, "Ze-cy")["strokes"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        !glyph(&ds, "ve-cy")["strokes"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Redrawing the Latin letter redraws its twin in the same change.
    let before = glyph(&ds, "o-cy")["outline"].clone();
    ok(&ds, &["glyph", "set-skeleton", "o", "--strokes", BOWL]);
    let o = glyph(&ds, "o");
    let o_cy = glyph(&ds, "o-cy");
    assert_eq!(o_cy["outline"], o["outline"], "{o_cy}");
    assert_ne!(o_cy["outline"], before);
    assert_eq!(o_cy["advance"], o["advance"]);

    // Undo takes the twin back with its letter.
    undo_latest(&ds);
    assert_eq!(glyph(&ds, "o-cy")["outline"], before);

    // A ligature of look-alikes starts from their letters' strokes.
    let ligature = ok(
        &ds,
        &["glyph", "new", "o-cy_o-cy", "--ligature-of", "o-cy,o-cy"],
    );
    let strokes = glyph(&ds, "o-cy_o-cy")["strokes"].clone();
    assert_eq!(
        strokes.as_array().unwrap().len(),
        2 * glyph(&ds, "o")["strokes"].as_array().unwrap().len(),
        "{ligature}"
    );

    // The look-alike keeps its script's pen: a Cyrillic style draws the
    // Latin skeleton heavier in `о`, and the font read back from disk
    // matches.
    ok(&ds, &["glyph", "derive", "--all"]);
    let heavy = r#"{"shape":"ellipse","width":140,"contrast":0.1}"#;
    let changed = ok(
        &ds,
        &["font", "set-script-style", "cyrillic", "--pen", heavy],
    );
    assert!(
        changed["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g == "o-cy"),
        "{changed}"
    );
    let o_cy = glyph(&ds, "o-cy");
    assert_ne!(o_cy["outline"], glyph(&ds, "o")["outline"], "{o_cy}");
    assert_eq!(o_cy["effective_pen"]["width"], 140.0, "{o_cy}");

    // Nothing new to check, and it builds.
    let problems = ok(&ds, &["check"]);
    let about_twins: Vec<&Value> = problems["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["glyph"] == "o-cy" || p["glyph"] == "A-cy")
        .collect();
    assert!(about_twins.is_empty(), "{about_twins:?}");
}

#[test]
fn link_lookalikes_links_what_is_drawn_alike_and_lists_the_rest() {
    let (_dir, ds) = latin_and_cyrillic();
    // Every twin that the template creates as a look-alike is linked
    // already. The Cyrillic template now creates `һ` from `h` too
    // (`same_as`), so it has no unlinked placeholder left. Here an empty `һ`
    // added by hand stands for a placeholder that nobody has drawn yet. It
    // is now linked, and as wide as its letter.
    ok(&ds, &["glyph", "delete", "shha-cy"]);
    ok(&ds, &["glyph", "new", "shha-cy", "--unicode", "U+04BB"]);
    let first = ok(&ds, &["font", "link-lookalikes"]);
    let shha = first["linked"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["glyph"] == "shha-cy")
        .unwrap_or_else(|| panic!("{first}"));
    assert_eq!(shha["source"], "h");
    assert_eq!(shha["advance"], glyph(&ds, "h")["advance"]);
    let again = ok(&ds, &["font", "link-lookalikes"]);
    assert_eq!(again["linked"], serde_json::json!([]), "{again}");
    assert_eq!(
        again["reply"],
        Value::Null,
        "nothing changes, nothing recorded"
    );
    assert!(
        first["already"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["glyph"] == "o-cy" && p["source"] == "o"),
        "{first}"
    );

    // Two twins, each drawn its own way: `о` the same as `o` but moved
    // sideways, and `а` drawn differently.
    ok(&ds, &["glyph", "set-skeleton", "o", "--strokes", BOWL]);
    ok(&ds, &["glyph", "detach", "o-cy"]);
    let o_cy = glyph(&ds, "o-cy");
    assert_eq!(o_cy["components"], serde_json::json!([]), "{o_cy}");
    assert_eq!(o_cy["strokes"][0]["id"], "bowl", "{o_cy}");
    let left = o_cy["outline"].clone();
    ok(&ds, &["glyph", "set-sidebearings", "o-cy", "--left", "90"]);
    assert_ne!(glyph(&ds, "o-cy")["outline"], left);
    ok(&ds, &["glyph", "detach", "a-cy"]);
    ok(&ds, &["glyph", "set-skeleton", "a-cy", "--strokes", STEM]);

    let changes = applied_changes(&ds);
    let linked = ok(&ds, &["font", "link-lookalikes"]);
    assert_eq!(applied_changes(&ds), changes + 1, "one undo step");
    let links = linked["linked"].as_array().unwrap();
    assert_eq!(links.len(), 1, "{linked}");
    assert_eq!(links[0]["glyph"], "o-cy");
    assert_eq!(links[0]["source"], "o");
    assert!(links[0]["offset"].as_f64().unwrap() > 0.0, "{linked}");
    assert!(
        linked["different"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["glyph"] == "a-cy" && p["source"] == "a" && p["reason"].is_string()),
        "{linked}"
    );
    // Linked in place: moved by the offset, with its advance kept.
    let o_cy = glyph(&ds, "o-cy");
    assert_eq!(o_cy["strokes"], serde_json::json!([]));
    assert_eq!(o_cy["components"][0]["base"], "o");
    assert_eq!(o_cy["components"][0]["transform"][4], links[0]["offset"]);
    assert_eq!(links[0]["advance"], links[0]["advance_before"], "{linked}");
    // `а` is left as drawn.
    assert_eq!(glyph(&ds, "a-cy")["strokes"][0]["id"], "stem");

    // One undo puts `о`'s own strokes back.
    undo_latest(&ds);
    assert_eq!(glyph(&ds, "o-cy")["strokes"][0]["id"], "bowl");
}

#[test]
fn glyph_link_and_detach_round_trip_with_plain_refusals() {
    let (_dir, ds) = latin_and_cyrillic();
    ok(&ds, &["glyph", "set-skeleton", "o", "--strokes", BOWL]);
    ok(&ds, &["glyph", "detach", "ie-cy"]);

    // Link `а` to a letter that it is not drawn like. It is replaced, placed
    // where the source stands, and made as wide as the source.
    let linked = ok(&ds, &["glyph", "link", "ie-cy", "--to", "o"]);
    assert_eq!(linked["link"]["offset"], 0.0, "{linked}");
    let ie_cy = glyph(&ds, "ie-cy");
    assert_eq!(ie_cy["outline"], glyph(&ds, "o")["outline"], "{ie_cy}");
    assert_eq!(ie_cy["advance"], glyph(&ds, "o")["advance"], "{ie_cy}");
    undo_latest(&ds);
    assert!(
        !glyph(&ds, "ie-cy")["strokes"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Each refusal says what happened and what to do.
    let itself = fails(&ds, &["glyph", "link", "o", "--to", "o"]);
    assert_eq!(itself["code"], "validation", "{itself}");
    assert!(itself["hint"].is_string(), "{itself}");
    let missing = fails(&ds, &["glyph", "link", "o-cy", "--to", "nosuch"]);
    assert_eq!(missing["code"], "not_found", "{missing}");
    let nothing = fails(&ds, &["glyph", "detach", "o"]);
    assert_eq!(nothing["code"], "validation", "{nothing}");
    assert!(nothing["hint"].is_string(), "{nothing}");
    // A letter cannot be built from its own look-alike.
    let cycle = fails(&ds, &["glyph", "link", "o", "--to", "o-cy"]);
    assert!(
        cycle["message"]
            .as_str()
            .unwrap()
            .contains("already built from"),
        "{cycle}"
    );
    assert!(
        cycle["hint"].as_str().unwrap().contains("detach"),
        "{cycle}"
    );
}

#[test]
fn a_part_builds_a_glyph_from_another_and_follows_it() {
    let (_dir, ds) = latin_and_cyrillic();
    ok(&ds, &["glyph", "set-skeleton", "o", "--strokes", BOWL]);
    ok(&ds, &["glyph", "new", "o.double", "--advance", "1200"]);

    // Two parts, the second moved sideways.
    ok(&ds, &["glyph", "add-part", "o.double", "o"]);
    ok(
        &ds,
        &["glyph", "add-part", "o.double", "o", "--at", "600,0"],
    );
    let double = glyph(&ds, "o.double");
    let parts: Vec<&Value> = double["components"].as_array().unwrap().iter().collect();
    assert_eq!(parts.len(), 2, "{double}");
    assert_eq!(parts[1]["transform"][4], 600.0, "{double}");
    let one = glyph(&ds, "o")["outline"].as_array().unwrap().len();
    assert_eq!(double["outline"].as_array().unwrap().len(), 2 * one);

    // A change to the part reaches the glyph.
    let before = double["outline"].clone();
    ok(&ds, &["glyph", "set-skeleton", "o", "--strokes", STEM]);
    assert_ne!(glyph(&ds, "o.double")["outline"], before);

    // The part cannot hold the glyph that it is part of.
    let cycle = fails(&ds, &["glyph", "add-part", "o", "o.double"]);
    assert_eq!(cycle["code"], "validation", "{cycle}");
    assert!(cycle["hint"].is_string(), "{cycle}");
    let scale = fails(&ds, &["glyph", "add-part", "o.double", "o", "--scale", "0"]);
    assert_eq!(scale["code"], "validation", "{scale}");

    // Removing the part removes every placement of it; a second request
    // names the parts that are left.
    ok(&ds, &["glyph", "remove-part", "o.double", "o"]);
    assert_eq!(glyph(&ds, "o.double")["components"], serde_json::json!([]));
    let gone = fails(&ds, &["glyph", "remove-part", "o.double", "o"]);
    assert!(
        gone["hint"].as_str().unwrap().contains("add-part"),
        "{gone}"
    );
    undo_latest(&ds);
    assert_eq!(
        glyph(&ds, "o.double")["components"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Detaching copies the parts in as the glyph's own strokes, with
    // distinct ids.
    ok(&ds, &["glyph", "detach", "o.double"]);
    let detached = glyph(&ds, "o.double");
    let ids: Vec<&str> = detached["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["stem", "stem-2"], "{detached}");
    assert_eq!(detached["components"], serde_json::json!([]));
}

#[test]
fn the_part_commands_are_in_the_schema() {
    let v = crate::schema();
    let names: Vec<&str> = v["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    for command in [
        "font link-lookalikes",
        "glyph link <name> --to <source>",
        "glyph detach <name> --part <part>",
        "glyph add-part <name> <part> --at x,y --scale --rotate",
        "glyph remove-part <name> <part>",
    ] {
        assert!(names.contains(&command), "{command} missing");
    }
}

/// The right edge of a glyph's ink, from `glyph measure`.
fn ink_right(font: &Path, style: &str, name: &str) -> f64 {
    let m = ok(font, &["--in-style", style, "glyph", "measure", name]);
    m["bbox"][2].as_f64().unwrap()
}

/// Where the part `o` sits in `b`: its ink, moved by the placement once. A
/// style at another weight can give `b` its own fraction of the pen. Then `b`
/// draws `o` with that pen, and the expected ink is that of a glyph holding
/// only `o`, at that pen and that placement. The probe holds `o` twice at the
/// same place: the ink is the same as one, and it is not the one glyph that a
/// look-alike is, which would draw `o` as `o` is drawn alone.
fn assert_part_sits_once(font: &Path, style: &str) {
    let shown = ok(font, &["--in-style", style, "glyph", "show", "b"]);
    let b = shown["glyph"].clone();
    let dx = b["components"][0]["transform"][4].as_f64().unwrap();
    let expected = if shown["parts"][0]["drawn"] == "skeleton" {
        let probe = format!("o.probe.{}", style.to_lowercase());
        let placed = serde_json::json!({"base": "o", "transform": [1.0, 0.0, 0.0, 1.0, dx, 0.0]});
        let ops = serde_json::json!([
            {"op": "add_glyph", "name": probe, "advance": b["advance"]},
            {"op": "set_pen_scale", "glyph": probe, "scale": b["pen_scale"]},
            {"op": "set_components", "glyph": probe,
             "components": [placed.clone(), placed]},
        ]);
        ok(
            font,
            &["--in-style", style, "batch", "--ops", &ops.to_string()],
        );
        let right = ink_right(font, style, &probe);
        ok(font, &["--in-style", style, "glyph", "delete", &probe]);
        right
    } else {
        ink_right(font, style, "o") + dx
    };
    let got = ink_right(font, style, "b");
    assert!(
        (got - expected).abs() < 0.5,
        "{style}: b ends at {got}, the part placed once ends at {expected}"
    );
}

#[test]
fn a_part_respaced_with_the_glyph_built_from_it_moves_once() {
    let (_dir, ds) = latin_and_cyrillic();
    ok(&ds, &["glyph", "derive", "--all"]);
    // `b` comes before `o`, and its bowl's right edge is `o`'s, moved
    // sideways.
    ok(&ds, &["glyph", "add-part", "b", "o", "--at", "100,0"]);
    assert_part_sits_once(&ds, "Regular");

    // Spacing everything: each glyph ends up where the rule puts it, with
    // the part moved once, whichever of the two comes first.
    let spaced = ok(&ds, &["font", "space", "--tightness", "1.3"]);
    let said = |name: &str| {
        spaced["spaced"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["glyph"] == name)
            .unwrap()
            .clone()
    };
    let b = ok(&ds, &["glyph", "measure", "b"]);
    assert_eq!(b["left_sidebearing"], said("b")["left"], "{b}");
    assert_eq!(b["right_sidebearing"], said("b")["right"], "{b}");
    assert_part_sits_once(&ds, "Regular");

    // Moving the part again and drawing everything again keeps it placed once.
    ok(&ds, &["glyph", "set-sidebearings", "o", "--left", "70"]);
    assert_part_sits_once(&ds, "Regular");
    let heavy = r#"{"shape":"ellipse","width":100,"contrast":0.5}"#;
    ok(&ds, &["font", "set-style", "--pen", heavy]);
    assert_part_sits_once(&ds, "Regular");

    // A style drawn at another weight is spaced again the same way.
    let bold = ok(&ds, &["font", "add-style", "Bold", "--weight", "bold"]);
    assert!(bold.to_string().contains("respaced"), "{bold}");
    assert_part_sits_once(&ds, "Bold");
}

#[test]
fn a_ligature_composed_from_a_look_alike_follows_its_letter() {
    let (_dir, ds) = latin_and_cyrillic();
    // `е` (ie-cy) is the Latin `e` placed whole, and composes from its strokes.
    assert_eq!(glyph(&ds, "ie-cy")["components"][0]["base"], "e");
    let composed = ok(&ds, &["font", "add-ligatures", "--compose", "ie-cy"]);
    assert!(
        composed["composed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g == "ie-cy_ie-cy"),
        "{composed}"
    );
    let skeleton = |font: &Path| glyph(font, "ie-cy_ie-cy")["strokes"][0]["skeleton"].clone();
    let before = skeleton(&ds);

    // Redrawing the Latin `e` composes the ligature of `е` again, in the
    // same change, as a ligature updates with its own letters.
    let moved = ok(
        &ds,
        &[
            "glyph",
            "move-handle",
            "e",
            "--handle",
            "handle-bowl-0",
            "--dx",
            "20",
        ],
    );
    assert_ne!(skeleton(&ds), before, "{moved}");
    assert_eq!(glyph(&ds, "ie-cy_ie-cy")["composed"], true);

    // One undo step takes both back.
    undo_latest(&ds);
    assert_eq!(skeleton(&ds), before);
}

/// A Han font from the `cjk-basic` template, its characters accepted.
fn han() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// `glyph set-skeleton` on a glyph built from parts keeps the parts (a
/// drawing is strokes plus parts; setting strokes replaces strokes). The
/// reply says so: it names the parts and how to drop them. A glyph with no
/// parts gets no such line.
#[test]
fn set_skeleton_keeps_the_parts_and_names_them() {
    let (_dir, ds) = han();
    let strokes = r#"[{"id":"heng","role":"heng","skeleton":"M 100 400 L 900 400"}]"#;
    let reply = ok(
        &ds,
        &["glyph", "set-skeleton", "uni660E", "--strokes", strokes],
    );
    assert_eq!(
        reply["kept_parts"],
        serde_json::json!(["uni65E5.left", "uni6708"]),
        "{reply}"
    );
    let hint = reply["hint"].as_str().unwrap();
    assert!(
        hint.contains("glyph remove-part uni660E") && hint.contains("glyph set-components uni660E"),
        "{hint}"
    );
    let shown = glyph(&ds, "uni660E");
    assert_eq!(shown["components"].as_array().unwrap().len(), 2, "{shown}");
    assert_eq!(shown["strokes"].as_array().unwrap().len(), 1, "{shown}");
    // Once the parts are dropped as the hint says, there is nothing to keep
    // next time.
    assert!(
        hint.contains("glyph set-components uni660E --components none"),
        "{hint}"
    );
    ok(
        &ds,
        &["glyph", "set-components", "uni660E", "--components", "none"],
    );
    assert_eq!(glyph(&ds, "uni660E")["components"], serde_json::json!([]));
    let reply = ok(
        &ds,
        &["glyph", "set-skeleton", "uni660E", "--strokes", strokes],
    );
    assert!(reply.get("kept_parts").is_none(), "{reply}");
    assert!(reply.get("hint").is_none(), "{reply}");
}

/// `glyph set-components --components none` clears the parts, as its help
/// says and as a person types it. `[]` does the same, and undo puts the
/// parts back.
#[test]
fn set_components_none_clears_the_parts() {
    let (_dir, ds) = han();
    let parts = glyph(&ds, "uni660E")["components"].clone();
    assert_eq!(parts.as_array().unwrap().len(), 2, "{parts}");
    ok(
        &ds,
        &["glyph", "set-components", "uni660E", "--components", "none"],
    );
    assert_eq!(glyph(&ds, "uni660E")["components"], serde_json::json!([]));
    undo_latest(&ds);
    assert_eq!(glyph(&ds, "uni660E")["components"], parts);
    ok(
        &ds,
        &["glyph", "set-components", "uni660E", "--components", "[]"],
    );
    assert_eq!(glyph(&ds, "uni660E")["components"], serde_json::json!([]));
}

/// The outline's edges as straight segments (a curve by its end points),
/// from the `M x,y L x,y C … Z` paths `glyph show` prints.
fn segments(outline: &Value) -> Vec<((f64, f64), (f64, f64))> {
    let mut out = Vec::new();
    for contour in outline.as_array().unwrap() {
        let path = contour["path"].as_str().unwrap();
        let mut tokens: Vec<String> = Vec::new();
        for c in path.replace(',', " ").chars() {
            if c.is_ascii_alphabetic() {
                tokens.push(c.to_string());
                tokens.push(String::new());
            } else if c == ' ' {
                tokens.push(String::new());
            } else if let Some(last) = tokens.last_mut() {
                last.push(c);
            }
        }
        let tokens: Vec<&str> = tokens
            .iter()
            .map(String::as_str)
            .filter(|t| !t.is_empty())
            .collect();
        let (mut start, mut at) = ((0.0, 0.0), (0.0, 0.0));
        let mut i = 0;
        let mut command = "M";
        while i < tokens.len() {
            if tokens[i].chars().all(|c| c.is_ascii_alphabetic()) {
                command = tokens[i];
                i += 1;
                if command == "Z" {
                    out.push((at, start));
                    at = start;
                }
                continue;
            }
            let numbers = match command {
                "C" => 6,
                "Q" => 4,
                _ => 2,
            };
            let n: Vec<f64> = tokens[i..i + numbers]
                .iter()
                .map(|t| t.parse().unwrap())
                .collect();
            let to = (n[numbers - 2], n[numbers - 1]);
            if command == "M" {
                start = to;
            } else {
                out.push((at, to));
            }
            at = to;
            i += numbers;
        }
    }
    out
}

/// The ink that a line across the glyph passes through, as the length of
/// each run: along `y = at` between x `from` and `to` (stems), or along
/// `x = at` (bars) when `across` is false.
fn runs(outline: &Value, across: bool, at: f64, from: f64, to: f64) -> Vec<f64> {
    inked(outline, across, at, from, to)
        .into_iter()
        .map(|(a, b)| b - a)
        .collect()
}

/// Where each run of ink along that line starts and ends.
fn inked(outline: &Value, across: bool, at: f64, from: f64, to: f64) -> Vec<(f64, f64)> {
    let mut hits: Vec<f64> = segments(outline)
        .into_iter()
        .filter_map(|((x0, y0), (x1, y1))| {
            let (a0, b0, a1, b1) = if across {
                (y0, x0, y1, x1)
            } else {
                (x0, y0, x1, y1)
            };
            ((a0 - at) * (a1 - at) < 0.0).then(|| b0 + (at - a0) / (a1 - a0) * (b1 - b0))
        })
        .filter(|v| (from..to).contains(v))
        .collect();
    hits.sort_by(f64::total_cmp);
    hits.chunks(2)
        .filter(|pair| pair.len() == 2)
        .map(|pair| (pair[0], pair[1]))
        .collect()
}

fn all_near(widths: &[f64], expected: f64) -> bool {
    !widths.is_empty() && widths.iter().all(|w| (w - expected).abs() <= 1.0)
}

#[test]
fn a_squeezed_part_is_drawn_from_its_skeleton_at_the_fonts_weight_and_follows_it() {
    let (_dir, ds) = han();
    let ri = glyph(&ds, "uni65E5");
    let pen = ri["effective_pen"].clone();
    let stem = pen["width"].as_f64().unwrap();
    let bar = stem * (1.0 - pen["contrast"].as_f64().unwrap());
    // 日 on its own: stems and bars as the pen draws them.
    assert!(
        all_near(&runs(&ri["outline"], true, 250.0, 0.0, 1000.0), stem),
        "{ri}"
    );
    assert!(
        all_near(&runs(&ri["outline"], false, 500.0, -200.0, 1000.0), bar),
        "{ri}"
    );

    // 明 = 日 and 月 squeezed to 0.45 of the width. The skeletons are
    // squeezed and then drawn with the pen, so the strokes keep the font's
    // weight.
    let ming = r#"[{"base":"uni65E5","transform":[0.45,0,0,1,0,0]},{"base":"uni6708","transform":[0.45,0,0,1,500,0]}]"#;
    let set = ok(
        &ds,
        &["glyph", "set-components", "uni660E", "--components", ming],
    );
    assert_eq!(set["parts"][0]["drawn"], "skeleton", "{set}");
    assert!(
        set["parts"][0]["why"].as_str().unwrap().contains("pen"),
        "{set}"
    );
    let shown = ok(&ds, &["glyph", "show", "uni660E"]);
    assert_eq!(shown["parts"][1]["drawn"], "skeleton", "{shown}");
    let ming = shown["glyph"].clone();
    // 明 draws its parts with its own pen: the font's pen, at 明's fraction
    // of it (the template evens out the colour of the set character by
    // character).
    let pen = ming["effective_pen"].clone();
    let (stem, bar) = (
        pen["width"].as_f64().unwrap(),
        pen["width"].as_f64().unwrap() * (1.0 - pen["contrast"].as_f64().unwrap()),
    );
    let stems = runs(&ming["outline"], true, 250.0, 0.0, 480.0);
    assert_eq!(stems.len(), 2, "{stems:?}");
    assert!(all_near(&stems, stem), "stems {stems:?}, pen {stem}");
    let bars = runs(&ming["outline"], false, 225.0, -200.0, 1000.0);
    assert_eq!(bars.len(), 3, "{bars:?}");
    assert!(all_near(&bars, bar), "bars {bars:?}, pen {bar}");

    // The part stays a live reference: lowering 日's middle bar lowers it in
    // 明 in the same change, still at the pen's weight.
    // The box of 日 stays as the template draws it (252.6..747.4 across,
    // -25.4..768 up): a part placed squeezed keeps the box it filled when
    // its drawing changes, so a drawing that also moved the box would be
    // fitted back into the old one.
    let lowered = r#"[{"id":"l","role":"stem","skeleton":"M 252.6 -25.4 L 252.6 768"},{"id":"top","role":"crossbar","skeleton":"M 252.6 768 L 747.4 768"},{"id":"r","role":"stem","skeleton":"M 747.4 -25.4 L 747.4 768"},{"id":"mid","role":"crossbar","skeleton":"M 252.6 300 L 747.4 300"},{"id":"bottom","role":"crossbar","skeleton":"M 252.6 -25.4 L 747.4 -25.4"}]"#;
    ok(
        &ds,
        &["glyph", "set-skeleton", "uni65E5", "--strokes", lowered],
    );
    let followed = glyph(&ds, "uni660E");
    assert_eq!(followed["components"][0]["base"], "uni65E5");
    let bars = runs(&followed["outline"], false, 225.0, -200.0, 1000.0);
    assert!(all_near(&bars, bar), "bars {bars:?}");
    let centres: Vec<f64> = inked(&followed["outline"], false, 225.0, -200.0, 1000.0)
        .into_iter()
        .map(|(a, b)| (a + b) / 2.0)
        .collect();
    assert!(
        centres.iter().any(|y| (y - 300.0).abs() <= 1.0),
        "{centres:?}"
    );
    assert!(all_near(
        &runs(&followed["outline"], true, 150.0, 0.0, 480.0),
        stem
    ));

    // Undo takes 明 back with 日.
    undo_latest(&ds);
    assert_eq!(glyph(&ds, "uni660E")["outline"], ming["outline"]);

    // On disk, the `.glif` holds 明 as the pen drew it, for every UFO tool.
    // The references are kept in loveletter's own data.
    let glif = std::fs::read_to_string(
        ds.parent()
            .unwrap()
            .join("Han-Regular.ufo/glyphs/uni660E_.glif"),
    )
    .unwrap();
    assert!(!glif.contains("<component"), "{glif}");
    assert!(glif.contains("<contour"), "{glif}");
    assert!(glif.contains("<key>components</key>"), "{glif}");

    // `glyph add-part --scale` draws a part at the font's weight too.
    ok(&ds, &["glyph", "new", "kou.half", "--advance", "1000"]);
    let added = ok(
        &ds,
        &["glyph", "add-part", "kou.half", "uni53E3", "--scale", "0.5"],
    );
    assert_eq!(added["parts"][0]["drawn"], "skeleton", "{added}");
    let half = glyph(&ds, "kou.half");
    let stem = half["effective_pen"]["width"].as_f64().unwrap();
    assert!(
        all_near(&runs(&half["outline"], true, 200.0, 0.0, 1000.0), stem),
        "{half}"
    );
}

#[test]
fn a_font_saved_before_parts_were_drawn_from_skeletons_is_drawn_again() {
    let (_dir, ds) = han();
    let ming = r#"[{"base":"uni65E5","transform":[0.45,0,0,1,0,0]},{"base":"uni6708","transform":[0.45,0,0,1,500,0]}]"#;
    ok(
        &ds,
        &["glyph", "set-components", "uni660E", "--components", ming],
    );
    let drawn = glyph(&ds, "uni660E")["outline"].clone();

    // As an older loveletter saved it: the parts as component references,
    // with no contours of their own and nothing in the glyph's lib.
    let path = ds
        .parent()
        .unwrap()
        .join("Han-Regular.ufo/glyphs/uni660E_.glif");
    let glif = std::fs::read_to_string(&path).unwrap();
    let outline_start = glif.find("<outline>").unwrap();
    let outline_end = glif.find("</outline>").unwrap() + "</outline>".len();
    let key = glif.find("<key>components</key>").unwrap();
    let mut depth = 0;
    let mut end = key;
    for (i, _) in glif[key..].match_indices('<') {
        let rest = &glif[key + i..];
        if rest.starts_with("<array>") {
            depth += 1;
        } else if rest.starts_with("</array>") {
            depth -= 1;
            if depth == 0 {
                end = key + i + "</array>".len();
                break;
            }
        }
    }
    let old = format!(
        "{}<outline>\n\t\t<component base=\"uni65E5\" xScale=\"0.45\"/>\n\t\t<component base=\"uni6708\" xScale=\"0.45\" xOffset=\"500\"/>\n\t</outline>{}{}",
        &glif[..outline_start],
        &glif[outline_end..key],
        &glif[end..]
    );
    std::fs::write(&path, old).unwrap();

    // Read back, 明 is drawn from the skeletons again, as before.
    let read = glyph(&ds, "uni660E");
    assert_eq!(read["components"].as_array().unwrap().len(), 2, "{read}");
    for (across, at) in [(true, 250.0), (false, 225.0), (false, 700.0)] {
        let (was, is) = (
            inked(&drawn, across, at, -200.0, 1000.0),
            inked(&read["outline"], across, at, -200.0, 1000.0),
        );
        assert_eq!(was.len(), is.len(), "{was:?} {is:?}");
        for (a, b) in was.iter().zip(&is) {
            assert!(
                (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6,
                "{was:?} {is:?}"
            );
        }
    }
}

#[test]
fn a_part_only_moved_and_a_mark_stay_placed_by_their_outline() {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Demo", "--template", "latin-basic"])
        .assert()
        .success();
    let ds = dir.path().join("Demo.designspace");
    ok(&ds, &["glyph", "derive", "--all"]);

    // é is e and the acute, each placed as it is: the outline of `e`
    // unchanged, then the accent's outline moved to where its anchor puts it.
    let shown = ok(&ds, &["glyph", "show", "eacute"]);
    let parts = shown["parts"].as_array().unwrap();
    assert_eq!(parts[0]["base"], "e", "{shown}");
    assert_eq!(parts[0]["drawn"], "outline", "{shown}");
    assert_eq!(parts[1]["drawn"], "outline", "{shown}");
    assert!(
        parts[1]["why"].as_str().unwrap().contains("mark"),
        "{shown}"
    );
    let e = glyph(&ds, "e")["outline"].as_array().unwrap().clone();
    let eacute = shown["glyph"]["outline"].as_array().unwrap().clone();
    assert_eq!(eacute[..e.len()], e[..], "é starts with e's own outline");
    assert!(eacute.len() > e.len());

    // The `.glif` keeps both as plain components, for every UFO tool.
    let glif =
        std::fs::read_to_string(dir.path().join("Demo-Regular.ufo/glyphs/eacute.glif")).unwrap();
    assert!(glif.contains("<component base=\"e\"/>"), "{glif}");
    assert!(glif.contains("<component base=\"acutecomb\""), "{glif}");
    assert!(!glif.contains("<contour"), "{glif}");
}

/// In a family, the new strokes reach the other styles. The hint names
/// those styles, says that the same command drops the parts there too, and
/// says that the reply of that command names a style that keeps them.
#[test]
fn set_skeleton_names_the_styles_that_keep_their_parts() {
    let (_dir, ds) = han();
    ok(&ds, &["font", "add-style", "Bold"]);
    let strokes = r#"[{"id":"heng","role":"heng","skeleton":"M 100 400 L 900 400"}]"#;
    let reply = ok(
        &ds,
        &["glyph", "set-skeleton", "uni660E", "--strokes", strokes],
    );
    let hint = reply["hint"].as_str().unwrap();
    assert!(
        hint.contains("Bold took the strokes too") && hint.contains("reply names the style"),
        "{hint}"
    );
    let bold = ok(&ds, &["--in-style", "Bold", "glyph", "show", "uni660E"]);
    assert_eq!(
        bold["glyph"]["strokes"].as_array().unwrap().len(),
        1,
        "{bold}"
    );
    assert_eq!(
        bold["glyph"]["components"].as_array().unwrap().len(),
        2,
        "{bold}"
    );
}
