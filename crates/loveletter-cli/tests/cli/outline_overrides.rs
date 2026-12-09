//! CLI blackbox tests: outline overrides (`glyph override add|list|clear`).
//! An override moves one point of the drawn outline and is kept on top of
//! the drawing. These tests prove what a person or an agent sees of it: the
//! moved point in the outline, the list, one undo step per command, the
//! family's other styles taking it in their pen, a new pen keeping it, and a
//! change to its stroke's skeleton taking it away in the same change (undo
//! brings both back). A Han character laid out again keeps the overrides on
//! the parts whose skeleton stayed. The macOS editor drives the same commands
//! (the blackbox scenario `outline_points`); these cases need a family, a
//! new pen, a Han layout or a file that the editor does not show, so the CLI
//! owns them.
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

fn run(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

fn err(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert_eq!(v["ok"], false, "{args:?}: {v}");
    v["error"].clone()
}

/// A Latin font with every letter accepted, so it follows the style's pen.
fn latin() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// A Han font whose characters are composed from parts drawn from their
/// skeletons: 苁 is ⿱艹从.
fn han() -> (tempfile::TempDir, PathBuf) {
    let pen = json!({ "shape": "round", "width": 60, "contrast": 0.0 }).to_string();
    crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[
            &["font", "set-style", "--pen", &pen],
            &["glyph", "compose", "uni82C1", "--ids", "⿱艹从"],
        ],
    )
}

/// The on-curve points of a glyph's outline, as `glyph show` lists them.
fn points(font: &Path, glyph: &str) -> Vec<[f64; 2]> {
    let shown = ok(font, &["glyph", "show", glyph, "--fields", "outline"]);
    let mut out = Vec::new();
    for c in shown["glyph"]["outline"].as_array().unwrap() {
        let d = c["path"].as_str().unwrap();
        let mut words = d
            .split(|ch: char| ch.is_ascii_alphabetic() || ch == ',' || ch == ' ')
            .filter(|w| !w.is_empty());
        let kinds = d.chars().filter(|ch| ch.is_ascii_alphabetic());
        for kind in kinds {
            let take = match kind {
                'M' | 'L' => 2,
                'C' => 6,
                'Q' => 4,
                _ => 0,
            };
            let nums: Vec<f64> = (0..take)
                .filter_map(|_| words.next().and_then(|w| w.parse().ok()))
                .collect();
            if nums.len() >= 2 {
                out.push([nums[nums.len() - 2], nums[nums.len() - 1]]);
            }
        }
    }
    out
}

fn has_point(font: &Path, glyph: &str, p: [f64; 2]) -> bool {
    points(font, glyph)
        .iter()
        .any(|q| (q[0] - p[0]).abs() < 0.01 && (q[1] - p[1]).abs() < 0.01)
}

fn overrides(font: &Path, glyph: &str) -> Vec<Value> {
    ok(font, &["glyph", "override", "list", glyph])["overrides"]
        .as_array()
        .unwrap()
        .clone()
}

fn xy(v: &Value) -> [f64; 2] {
    [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
}

fn latest_change(font: &Path) -> u64 {
    ok(font, &["history"])["entries"][0]["id"].as_u64().unwrap()
}

#[test]
fn an_override_moves_one_point_and_clear_takes_it_back() {
    let (_dir, ds) = latin();
    let before = points(&ds, "n");
    let r = ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:left",
            "--by",
            "8,0",
        ],
    );
    // The right corner of the stem's foot, 8 units further right.
    assert_eq!(r["added"]["id"], 1, "{r}");
    assert_eq!(r["added"]["changed"], false, "{r}");
    let point = xy(&r["added"]["point"]);
    let moved = xy(&r["added"]["moved_to"]);
    assert_eq!(moved, [point[0] + 8.0, point[1]], "{r}");
    assert!(
        has_point(&ds, "n", moved),
        "the outline holds the moved point"
    );
    assert!(!has_point(&ds, "n", point), "and no longer the drawn one");
    // Every other point stays where the strokes put it.
    let after = points(&ds, "n");
    assert_eq!(after.len(), before.len());
    let unmoved = before
        .iter()
        .zip(&after)
        .filter(|(a, b)| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01)
        .count();
    assert_eq!(unmoved, before.len() - 1, "only the one point moved");
    // The list and `glyph show` name it.
    let listed = overrides(&ds, "n");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["anchor"], "stem@1:left");
    assert_eq!(listed[0]["stale"], Value::Null);
    let shown = ok(&ds, &["glyph", "show", "n"]);
    assert_eq!(shown["glyph"]["overrides"][0]["at"]["stroke"], "stem");
    assert_eq!(shown["override_states"][0]["moved_to"], json!(moved));

    // The moved point, given again, takes a further move on the same override.
    let at = format!("{},{}", moved[0], moved[1]);
    let r = ok(
        &ds,
        &["glyph", "override", "add", "n", "--at", &at, "--by", "2,0"],
    );
    assert_eq!(r["added"]["id"], 1, "{r}");
    assert_eq!(r["added"]["changed"], true, "{r}");
    assert_eq!(xy(&r["added"]["moved_to"]), [point[0] + 10.0, point[1]]);

    let r = ok(&ds, &["glyph", "override", "clear", "n"]);
    assert_eq!(r["overrides"], json!([]), "{r}");
    assert_eq!(points(&ds, "n"), before, "the strokes draw n again");
}

#[test]
fn each_command_is_one_undo_step() {
    let (_dir, ds) = latin();
    let before = points(&ds, "n");
    ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:right",
            "--by",
            "-6,0",
        ],
    );
    let added = points(&ds, "n");
    let id = latest_change(&ds).to_string();
    ok(&ds, &["undo", "--id", &id]);
    assert!(overrides(&ds, "n").is_empty());
    assert_eq!(points(&ds, "n"), before);
    ok(&ds, &["redo", "--id", &id]);
    assert_eq!(overrides(&ds, "n").len(), 1);
    assert_eq!(points(&ds, "n"), added);
}

#[test]
fn a_heavier_pen_moves_the_same_point_in_proportion() {
    let (_dir, ds) = latin();
    ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:left",
            "--by",
            "8,0",
        ],
    );
    let pen = json!({ "shape": "ellipse", "width": 117, "contrast": 0.1, "angle_deg": 0 });
    ok(&ds, &["font", "set-style", "--pen", &pen.to_string()]);
    let listed = overrides(&ds, "n");
    assert_eq!(listed.len(), 1, "a new pen keeps the override");
    let o = &listed[0];
    assert_eq!(o["stale"], Value::Null, "{o}");
    assert_eq!(o["pen"], 117.0, "{o}");
    // 8 units under a pen of 78 are 12 under a pen of 117.
    assert_eq!(o["by"], json!([12.0, 0.0]), "{o}");
    let point = xy(&o["point"]);
    assert_eq!(xy(&o["moved_to"]), [point[0] + 12.0, point[1]]);
    assert!(has_point(&ds, "n", xy(&o["moved_to"])));
    // Spacing slides the stroke and keeps its shape, so the override stays.
    ok(&ds, &["glyph", "set-sidebearings", "n", "--left", "90"]);
    let listed = overrides(&ds, "n");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["stale"], Value::Null, "{}", listed[0]);
}

#[test]
fn the_family_takes_the_override_in_each_style_pen() {
    let (_dir, ds) = latin();
    ok(&ds, &["font", "add-style", "Bold"]);
    let r = ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:left",
            "--by",
            "8,0",
        ],
    );
    assert_eq!(r["styles"][0]["style"], "Bold", "{r}");
    assert_eq!(r["styles"][0]["carried"], true, "{r}");
    let bold = ok(
        &ds,
        &["--in-style", "Bold", "glyph", "override", "list", "n"],
    );
    let o = &bold["overrides"][0];
    assert_eq!(o["stale"], Value::Null, "{bold}");
    let pen = o["pen"].as_f64().unwrap();
    assert!(pen > 78.0, "Bold draws n with a heavier pen: {o}");
    let by = o["by"][0].as_f64().unwrap();
    assert!((by - 8.0 * pen / 78.0).abs() < 0.02, "{o}");

    // A style that overrides the outline its own way keeps its own.
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "--only",
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:right",
            "--by",
            "-5,0",
        ],
    );
    let r = ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@0:left",
            "--by",
            "0,4",
        ],
    );
    let kept = &r["styles"][0]["kept"][0];
    assert_eq!(kept["glyph"], "n", "{r}");
    assert_eq!(
        kept["reason"], "this style overrides the outline its own way",
        "{r}"
    );
    assert_eq!(
        ok(
            &ds,
            &["--in-style", "Bold", "glyph", "override", "list", "n"]
        )["overrides"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

/// The skeleton of `n` with its arch's top raised by `lift` units, and its
/// stem as the template draws it.
fn n_strokes(ds: &Path, lift: f64) -> String {
    let shown = ok(ds, &["glyph", "show", "n", "--fields", "strokes"]);
    let mut strokes = shown["glyph"]["strokes"].clone();
    for s in strokes.as_array_mut().unwrap() {
        if s["id"] == "arch" {
            let d = s["skeleton"].as_str().unwrap().to_owned();
            s["skeleton"] = json!(d.replace(" 462 ", &format!(" {} ", 462.0 + lift)));
        }
    }
    strokes.to_string()
}

#[test]
fn reshaping_a_stroke_drops_its_override_and_undo_brings_both_back() {
    let (_dir, ds) = latin();
    ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:left",
            "--by",
            "8,0",
        ],
    );
    // A point on the arch: the inside of its top.
    let arch = ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "arch@0.327:right",
            "--by",
            "0,6",
        ],
    );
    assert_eq!(arch["added"]["id"], 2, "{arch}");
    let both = points(&ds, "n");

    // Redraw the arch: its override goes, the stem's stays.
    let r = ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "n",
            "--strokes",
            &n_strokes(&ds, 4.0),
        ],
    );
    let dropped = r["dropped_overrides"]
        .as_array()
        .expect("the reply names it");
    assert_eq!(dropped.len(), 1, "{r}");
    assert_eq!(dropped[0]["glyph"], "n");
    assert_eq!(dropped[0]["id"], 2);
    assert_eq!(
        dropped[0]["reason"],
        "its stroke `arch` was redrawn, so the override was dropped"
    );
    assert!(r["next_step"].as_str().unwrap().contains("undo"), "{r}");
    let left = overrides(&ds, "n");
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["anchor"], "stem@1:left");
    assert_eq!(left[0]["stale"], Value::Null);

    // Undo brings the arch and its override back together.
    let id = latest_change(&ds).to_string();
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(overrides(&ds, "n").len(), 2);
    assert_eq!(points(&ds, "n"), both);
    ok(&ds, &["redo", "--id", &id]);
    assert_eq!(overrides(&ds, "n").len(), 1);
}

#[test]
fn deleting_or_scaling_a_stroke_drops_its_override() {
    let (_dir, ds) = latin();
    ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:left",
            "--by",
            "8,0",
        ],
    );
    ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "arch@0.327:right",
            "--by",
            "0,6",
        ],
    );
    let r = ok(&ds, &["glyph", "delete-stroke", "n", "--stroke", "arch"]);
    assert_eq!(
        r["dropped_overrides"][0]["reason"],
        "its stroke `arch` was deleted, so the override was dropped",
        "{r}"
    );
    // A scale across would leave a lone upright stem the same shape; a scale
    // up shortens it.
    let r = ok(&ds, &["glyph", "transform", "n", "--scale-y", "0.9"]);
    assert_eq!(r["dropped_overrides"][0]["id"], 1, "{r}");
    assert!(overrides(&ds, "n").is_empty());
}

#[test]
fn the_review_names_a_stale_override_and_its_fix_anchors_it_again() {
    let (_dir, ds) = latin();
    ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:left",
            "--by",
            "8,0",
        ],
    );
    // The same override, anchored two pens off the stroke: no outline point
    // lies near its place.
    let shown = ok(&ds, &["glyph", "show", "n", "--fields", "overrides"]);
    let mut far = shown["glyph"]["overrides"].clone();
    far[0]["at"]["across"] = json!(2.5);
    let ops = json!([{ "op": "set_overrides", "glyph": "n", "overrides": far }]).to_string();
    ok(&ds, &["batch", "--ops", &ops]);
    assert_eq!(
        overrides(&ds, "n")[0]["stale"],
        "no outline point lies near its place"
    );
    let review = ok(&ds, &["glyph", "review", "n"]);
    let finding = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == "override_stale")
        .unwrap_or_else(|| panic!("no override_stale: {review}"))
        .clone();
    let fix: Vec<String> = finding["fix"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        &fix[..5],
        ["glyph", "override", "add", "n", "--id"],
        "{finding}"
    );
    let fix: Vec<&str> = fix.iter().map(String::as_str).collect();
    ok(&ds, &fix);
    assert_eq!(overrides(&ds, "n")[0]["stale"], Value::Null);
}

#[test]
fn wrong_points_and_handles_are_refused_with_a_next_step() {
    let (_dir, ds) = latin();
    let e = err(
        &ds,
        &[
            "glyph", "override", "add", "n", "--at", "300,200", "--by", "5,0",
        ],
    );
    assert!(
        e["message"].as_str().unwrap().contains("the nearest is at"),
        "{e}"
    );
    assert!(e["hint"].as_str().unwrap().contains("--at"), "{e}");
    // The stem's foot is a corner between two straight lines: it has no
    // handles.
    let e = err(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:left",
            "--by",
            "5,0",
            "--handle",
            "in",
        ],
    );
    assert!(
        e["message"].as_str().unwrap().contains("straight line"),
        "{e}"
    );
    let e = err(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "bowl@0.5:left",
            "--by",
            "5,0",
        ],
    );
    assert!(e["hint"].as_str().unwrap().contains("stem"), "{e}");
    let e = err(&ds, &["glyph", "override", "clear", "n"]);
    assert!(
        e["hint"].as_str().unwrap().contains("glyph override add"),
        "{e}"
    );
    let e = err(
        &ds,
        &["glyph", "override", "add", "n", "--at", "stem@1:left"],
    );
    assert!(e["hint"].as_str().unwrap().contains("--by"), "{e}");
    ok(&ds, &["glyph", "bake", "o"]);
    let e = err(
        &ds,
        &[
            "glyph", "override", "add", "o", "--at", "0,0", "--by", "1,0",
        ],
    );
    assert!(
        e["hint"].as_str().unwrap().contains("glyph unbake o"),
        "{e}"
    );
}

#[test]
fn the_file_keeps_the_overrides_in_a_format_of_their_own() {
    let (_dir, ds) = latin();
    ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:left",
            "--by",
            "8,0",
        ],
    );
    let glif = ds.parent().unwrap().join("Demo-Regular.ufo/glyphs/n.glif");
    let text = std::fs::read_to_string(&glif).unwrap();
    assert!(text.contains("<key>outline_overrides</key>"), "{text}");
    assert_eq!(
        ok(&ds, &["font", "info"])["format"]["written"],
        crate::format_number::newest()
    );
    // A newer format of the overrides is refused, not misread.
    let at = text.find("<key>outline_overrides</key>").unwrap();
    let from = text[at..].find("<integer>1</integer>").unwrap() + at;
    let mut newer = text.clone();
    newer.replace_range(
        from..from + "<integer>1</integer>".len(),
        "<integer>2</integer>",
    );
    std::fs::write(&glif, newer).unwrap();
    let e = err(&ds, &["glyph", "show", "n"]);
    assert!(
        e["message"].as_str().unwrap().contains("newer Loveletter"),
        "{e}"
    );
}

/// An on-curve point of 苁: of its top part 艹 (`top`), or of its bottom
/// part 从.
fn point_of_part(ds: &Path, top: bool) -> [f64; 2] {
    let pts = points(ds, "uni82C1");
    *pts.iter()
        .filter(|p| {
            if top {
                p[1] > 600.0
            } else {
                p[1] < 450.0 && p[1] > 50.0
            }
        })
        .min_by(|a, b| a[0].total_cmp(&b[0]))
        .unwrap()
}

/// The `.glif` file that holds `name`.
fn glif_of(ds: &Path, name: &str) -> PathBuf {
    let wanted = format!("<glyph name=\"{name}\"");
    let glyphs = ds.parent().unwrap().join("Han-Regular.ufo/glyphs");
    std::fs::read_dir(glyphs)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| std::fs::read_to_string(p).is_ok_and(|t| t.contains(&wanted)))
        .unwrap_or_else(|| panic!("no .glif holds {name}"))
}

/// Leave 苁 as an older layout rule left it, the way `compose_han` does: no
/// layout version in its file, and its first part 30 units higher.
fn as_an_older_rule_left_it(ds: &Path) {
    let glif = glif_of(ds, "uni82C1");
    let mut text = std::fs::read_to_string(&glif).unwrap();
    let start = text.find("<key>layout_engine</key>").unwrap();
    let end = text[start..].find("</integer>").unwrap() + start + "</integer>".len();
    let start = text[..start].rfind('\n').map_or(start, |at| at + 1);
    let end = text[end..].find('\n').map_or(end, |at| end + at + 1);
    text.replace_range(start..end, "");
    let at = text.find("<key>transform</key>").unwrap();
    let mut from = at;
    for _ in 0..6 {
        from = text[from..].find("<real>").unwrap() + from + "<real>".len();
    }
    let to = text[from..].find("</real>").unwrap() + from;
    let y: f64 = text[from..to].parse().unwrap();
    text.replace_range(from..to, &format!("{}", y + 30.0));
    std::fs::write(&glif, text).unwrap();
}

#[test]
fn a_han_character_laid_out_again_keeps_the_overrides_of_unchanged_parts() {
    let (_dir, ds) = han();
    for top in [true, false] {
        let p = point_of_part(&ds, top);
        let at = format!("{},{}", p[0], p[1]);
        ok(
            &ds,
            &[
                "glyph", "override", "add", "uni82C1", "--at", &at, "--by", "4,0",
            ],
        );
    }
    let still = |ds: &Path, why: &str| {
        let listed = overrides(ds, "uni82C1");
        assert_eq!(listed.len(), 2, "{why}: {listed:?}");
        for o in &listed {
            assert_eq!(o["stale"], Value::Null, "{why}: {o}");
        }
    };
    still(&ds, "as added");
    // The layout rule lays 苁 out again and moves 艹 back down 30 units:
    // the parts keep their skeletons, so both overrides stay on them.
    as_an_older_rule_left_it(&ds);
    let r = ok(&ds, &["glyph", "compose", "--stale"]);
    assert_eq!(r["composed"], 1, "{r}");
    still(&ds, "after glyph compose --stale");
    // A heavier pen lays it out again too: the parts move and are squeezed
    // anew.
    let pen = json!({ "shape": "round", "width": 72, "contrast": 0.0 }).to_string();
    ok(&ds, &["font", "set-style", "--pen", &pen]);
    still(&ds, "after a heavier pen");

    // Redrawing the bottom part 从 (every stroke a few units longer) drops
    // the override on it in 苁, and keeps the one on 艹.
    let shown = ok(&ds, &["glyph", "show", "uni4ECE", "--fields", "strokes"]);
    let mut strokes = shown["glyph"]["strokes"].clone();
    for s in strokes.as_array_mut().unwrap() {
        let d = s["skeleton"].as_str().unwrap().to_owned();
        let (head, last) = d.trim().rsplit_once(' ').unwrap();
        s["skeleton"] = json!(format!("{head} {}", last.parse::<f64>().unwrap() + 6.0));
    }
    let r = ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "uni4ECE",
            "--strokes",
            &strokes.to_string(),
        ],
    );
    let dropped = r["dropped_overrides"]
        .as_array()
        .expect("the reply names it");
    assert_eq!(dropped.len(), 1, "{r}");
    assert_eq!(dropped[0]["glyph"], "uni82C1", "{r}");
    assert_eq!(dropped[0]["id"], 2, "{r}");
    let listed = overrides(&ds, "uni82C1");
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0]["id"], 1, "{listed:?}");
    // Undo brings the part's strokes and the override back together.
    let id = latest_change(&ds).to_string();
    ok(&ds, &["undo", "--id", &id]);
    still(&ds, "after the undo");
}

#[test]
fn the_points_list_gives_each_outline_point_its_anchor_and_its_overrides() {
    let (_dir, ds) = latin();
    ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:left",
            "--by",
            "8,0",
        ],
    );
    let r = ok(&ds, &["glyph", "override", "list", "n", "--points"]);
    // The same overrides as the list without points.
    assert_eq!(r["overrides"], json!(overrides(&ds, "n")), "{r}");
    let listed = r["points"].as_array().unwrap();
    // Each is an on-curve point of the outline, where `glyph show` draws it.
    let drawn = points(&ds, "n");
    for p in listed {
        assert!(
            drawn
                .iter()
                .any(|q| (q[0] - xy(&p["at"])[0]).abs() < 0.01
                    && (q[1] - xy(&p["at"])[1]).abs() < 0.01),
            "{p} is not a point of {drawn:?}"
        );
        // Each point lies on one of n's strokes, which its anchor names.
        let stroke = p["stroke"].as_str().unwrap();
        assert!(["stem", "arch"].contains(&stroke), "{p}");
        assert!(
            p["anchor"]
                .as_str()
                .unwrap()
                .starts_with(&format!("{stroke}@")),
            "{p}"
        );
    }
    assert!(listed.len() >= 8, "{r}");
    // The point that the override moves says so, in units.
    let moved: Vec<&Value> = listed.iter().filter(|p| p["moves"].is_array()).collect();
    assert_eq!(moved.len(), 1, "{r}");
    assert_eq!(moved[0]["anchor"], "stem@1:left");
    assert_eq!(moved[0]["moves"], json!([{ "id": 1, "by": [8.0, 0.0] }]));
    // `at` is what `glyph override add --at` takes: a new override moves
    // exactly that point, and one on the moved point changes its override.
    let other = listed.iter().find(|p| p["moves"].is_null()).unwrap();
    let [x, y] = xy(&other["at"]);
    let added = ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            &format!("{x},{y}"),
            "--by",
            "0,4",
            "--dry-run",
        ],
    );
    assert_eq!(xy(&added["added"]["point"]), [x, y], "{added}");
    assert_eq!(added["added"]["changed"], false);
    let [x, y] = xy(&moved[0]["at"]);
    let changed = ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            &format!("{x},{y}"),
            "--by",
            "1,0",
            "--dry-run",
        ],
    );
    assert_eq!(changed["added"]["id"], 1, "{changed}");
    assert_eq!(changed["added"]["changed"], true);
    // A baked glyph's outline is its source: it has no points to correct.
    ok(&ds, &["glyph", "bake", "o"]);
    let baked = ok(&ds, &["glyph", "override", "list", "o", "--points"]);
    assert_eq!(baked["points"], json!([]));
}
