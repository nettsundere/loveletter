//! CLI blackbox tests for four shape faults that a designer finds by eye in
//! a joined hand. `glyph review` and `font join check` name each fault, with
//! a fix that clears it:
//! - a lead-in that ends inside the letter's own counter
//!   (`stroke_end_in_counter`);
//! - a tail past the right edge, which the join replaces in a word but the
//!   letter alone shows (`tail_past_edge`);
//! - a ligature drawn from a letter that was redrawn since then
//!   (`ligature_stale`), which `glyph redraw-ligature` draws again from its
//!   letters;
//! - the round top of a stroke that doubles back, standing proud of the
//!   flag that leaves it (a `junction_bump` on the shoulder of r).
//!
//! These tests sit below the UI layer because the findings are read off the
//! glyphs' skeletons and ink, not off the accessibility tree. The apps list
//! the same findings in their Check window.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};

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

fn glyph(font: &Path, name: &str) -> Value {
    ok(font, &["glyph", "show", name])["glyph"].clone()
}

/// A font fresh from the joined Latin template, with its letters accepted.
fn cursive_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-cursive"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The findings that `glyph review` gives `name` under `code`.
fn findings(font: &Path, name: &str, code: &str) -> Vec<Value> {
    ok(font, &["glyph", "review", name])["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == code)
        .cloned()
        .collect()
}

/// The strokes JSON that a fix's `glyph set-skeleton … --strokes '…'` carries.
fn strokes_in(fix: &str) -> String {
    let (_, rest) = fix.split_once("--strokes '").expect("a set-skeleton fix");
    let (json, _) = rest
        .split_once('\'')
        .expect("the strokes close with a quote");
    json.to_owned()
}

/// The faults that `font join check` lists for `name` under `code`.
fn join_check_faults(font: &Path, name: &str, code: &str) -> Vec<Value> {
    ok(
        font,
        &["font", "join", "check", "--top", "1", "--no-legibility"],
    )["drawing_faults"]
        .as_array()
        .expect("join check lists drawing faults")
        .iter()
        .filter(|f| f["glyph"] == name && f["code"] == code)
        .cloned()
        .collect()
}

/// Set one stroke of `name` to `skeleton`, keeping the rest.
fn set_stroke(font: &Path, name: &str, stroke: &str, skeleton: &str) {
    let mut strokes = glyph(font, name)["strokes"].clone();
    let s = strokes
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["id"] == stroke)
        .expect("the stroke is there");
    s["skeleton"] = json!(skeleton);
    ok(
        font,
        &[
            "glyph",
            "set-skeleton",
            name,
            "--strokes",
            &strokes.to_string(),
        ],
    );
}

#[test]
fn a_lead_in_that_ends_inside_the_bowl_is_named_and_its_fix_ends_it_on_the_bowl() {
    let (_dir, ds) = cursive_font();
    // The template's o ends its lead-in on the bowl's skeleton, so there is
    // nothing to report.
    assert!(findings(&ds, "o", "stroke_end_in_counter").is_empty());

    // Run the lead-in on past the bowl, into the counter.
    set_stroke(&ds, "o", "entry", "M 0 30 C 66.8 109.6 90 180 110 245");
    let [found] = &findings(&ds, "o", "stroke_end_in_counter")[..] else {
        panic!("one remark: {:?}", ok(&ds, &["glyph", "review", "o"]));
    };
    assert_eq!(found["severity"], "medium");
    let message = found["message"].as_str().unwrap();
    assert!(
        message.starts_with("stroke `entry` ends ")
            && message.contains(" units inside the counter instead of on `bowl`: a join into it ends there, inside the counter"),
        "{message}"
    );
    // `font join check` names the same fault beside its pairs.
    let [fault] = &join_check_faults(&ds, "o", "stroke_end_in_counter")[..] else {
        panic!("join check names o once");
    };
    assert_eq!(fault["message"], found["message"]);

    // The fix ends the lead-in on the bowl. The remark is gone, and the
    // lead-in still starts where it did.
    let fix = found["fix"].as_str().unwrap();
    assert!(fix.starts_with("glyph set-skeleton o --strokes '"), "{fix}");
    ok(
        &ds,
        &["glyph", "set-skeleton", "o", "--strokes", &strokes_in(fix)],
    );
    assert!(findings(&ds, "o", "stroke_end_in_counter").is_empty());
    let entry = glyph(&ds, "o")["strokes"][0]["skeleton"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        entry.starts_with("M0,30 ") || entry.starts_with("M 0 30 "),
        "{entry}"
    );
    assert!(join_check_faults(&ds, "o", "stroke_end_in_counter").is_empty());
}

#[test]
fn a_tail_past_the_edge_that_the_join_replaces_is_named_and_cut_at_the_edge() {
    let (_dir, ds) = cursive_font();
    // A capital that leads: its foot ends on the exit plug, so there is
    // nothing to report.
    ok(&ds, &["glyph", "join", "L", "on"]);
    assert!(findings(&ds, "L", "tail_past_edge").is_empty());

    // A flourish 150 units past the advance.
    set_stroke(
        &ds,
        "L",
        "body",
        "M 230 560 C 252.2 621 256.1 688.7 320 700 C 343.4 704.1 334.1 663.4 330 640 C 294 435.9 290.9 314.8 220 120 C 201.6 69.5 173 34.3 120 25 C 93.9 20.4 75.4 53.9 80 80 C 86.4 116.4 135.2 62.7 170 50 C 280.2 9.9 383 -73.6 470 30 C 520 60 580 80 620 90",
    );
    let [found] = &findings(&ds, "L", "tail_past_edge")[..] else {
        panic!("one remark: {:?}", ok(&ds, &["glyph", "review", "L"]));
    };
    assert_eq!(found["severity"], "medium");
    assert_eq!(
        found["message"],
        "stroke `body` runs 150 units past the right edge: in a word the join replaces that tail, alone it shows"
    );
    let fix = found["fix"].as_str().unwrap();
    assert!(
        fix.starts_with("glyph set-skeleton L --strokes '")
            && fix.contains("or glyph set-sidebearings L --right 0"),
        "{fix}"
    );
    let [fault] = &join_check_faults(&ds, "L", "tail_past_edge")[..] else {
        panic!("join check names L once");
    };
    assert_eq!(fault["fix"], found["fix"]);

    // The fix cuts the tail at the edge.
    ok(
        &ds,
        &["glyph", "set-skeleton", "L", "--strokes", &strokes_in(fix)],
    );
    assert!(findings(&ds, "L", "tail_past_edge").is_empty());
    let body = glyph(&ds, "L")["strokes"][0]["skeleton"]
        .as_str()
        .unwrap()
        .to_owned();
    let last_x: f64 = body
        .split([' ', ','])
        .filter_map(|t| t.parse().ok())
        .collect::<Vec<f64>>()
        .iter()
        .rev()
        .nth(1)
        .copied()
        .unwrap();
    assert!((last_x - 470.0).abs() <= 1.0, "{body}");

    // A lowercase letter drawn to join ends on its plug, within the join's
    // own overlap, so it never has a tail.
    assert!(findings(&ds, "n", "tail_past_edge").is_empty());
}

#[test]
fn a_ligature_follows_its_letters_and_one_left_behind_is_stale_until_redrawn() {
    let (_dir, ds) = cursive_font();
    let s_entry = "M 0 30 C 126.1 180.2 67.1 332.2 150 510";
    ok(&ds, &["glyph", "new", "s_s", "--ligature-of", "s,s"]);
    let lig = glyph(&ds, "s_s");
    assert_eq!(lig["composed"], true, "{lig}");
    assert_eq!(lig["strokes"][0]["id"], "p1-entry");
    assert!(findings(&ds, "s_s", "ligature_stale").is_empty());

    // When the letter is redrawn, the ligature is drawn again from it in the
    // same change.
    let redrawn_entry = "M 0 30 C 110 200 80 340 150 510";
    set_stroke(&ds, "s", "entry", redrawn_entry);
    let lig = glyph(&ds, "s_s");
    assert_eq!(lig["composed"], true, "{lig}");
    let p1_entry = lig["strokes"][0]["skeleton"].as_str().unwrap();
    assert!(
        p1_entry.replace(' ', "").contains("110,200") || p1_entry.contains("110 200"),
        "{p1_entry}"
    );
    assert!(findings(&ds, "s_s", "ligature_stale").is_empty());

    // A hand edit makes the ligature the person's own. It stops following the
    // letter, and once the letter is redrawn again, the ligature has fallen
    // behind.
    ok(&ds, &["glyph", "set-advance", "s_s", "--advance", "700"]);
    assert_eq!(glyph(&ds, "s_s")["composed"], false);
    set_stroke(&ds, "s", "entry", s_entry);
    set_stroke(
        &ds,
        "s",
        "body",
        "M 150 510 C 220 400 250 320 240 200 C 237.4 125 235 25 160 25 C 122.7 25 113.9 61.5 90 90 C 170.3 43.6 260.4 -41 320 30",
    );
    // One remark for each part that fell behind, in the ligature's order.
    let [first, second] = &findings(&ds, "s_s", "ligature_stale")[..] else {
        panic!("two remarks: {:?}", ok(&ds, &["glyph", "review", "s_s"]));
    };
    assert_eq!(first["severity"], "medium");
    assert_eq!(
        first["message"],
        "`s` was drawn again after this ligature was last edited: its `p1-` strokes match it in 0 of 2; a word shows two shapes of the letter"
    );
    assert_eq!(
        second["message"],
        "`s` was drawn again after this ligature was last edited: its `p2-` strokes match it in 0 of 2; a word shows two shapes of the letter"
    );
    assert_eq!(
        first["fix"],
        "glyph redraw-ligature s_s (from its letters as they are now, losing edits of its own; it then follows them), or glyph delete s_s"
    );
    // `font review` ranks it among the glyphs that have a remark.
    let reviewed = ok(&ds, &["font", "review"]);
    assert!(
        reviewed["glyphs"].as_array().unwrap().iter().any(|g| {
            g["glyph"] == "s_s"
                && g["findings"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|f| f["code"] == "ligature_stale")
        }),
        "{reviewed}"
    );

    // Draw it again from its letters as they are now, in one undo step. From
    // here on it follows them.
    let redraw = ok(&ds, &["glyph", "redraw-ligature", "s_s"]);
    assert_eq!(redraw["redrawn"], json!(["s_s"]), "{redraw}");
    assert_eq!(redraw["kept"], json!([]), "{redraw}");
    assert!(findings(&ds, "s_s", "ligature_stale").is_empty());
    let lig = glyph(&ds, "s_s");
    assert_eq!(lig["composed"], true, "{lig}");
    assert_eq!(lig["ligature_of"], json!(["s", "s"]));
    assert_eq!(
        lig["advance"].as_f64().unwrap(),
        2.0 * glyph(&ds, "s")["advance"].as_f64().unwrap()
    );
    let history = ok(&ds, &["history"]);
    let latest = &history["entries"][0];
    assert_eq!(latest["summary"], "redraw ligature s_s from its letters");
    let id = latest["id"].to_string();
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(glyph(&ds, "s_s")["composed"], false);
    assert_eq!(findings(&ds, "s_s", "ligature_stale").len(), 2);

    // Every ligature at once. They are drawn already, so a second run changes
    // nothing.
    let all = ok(&ds, &["glyph", "redraw-ligature", "--all"]);
    assert_eq!(all["redrawn"], json!(["s_s"]), "{all}");
    let again = ok(&ds, &["glyph", "redraw-ligature", "--all"]);
    assert_eq!(again["redrawn"], json!([]), "{again}");
    assert_eq!(again["unchanged"], json!(["s_s"]), "{again}");
    assert!(again["reply"].is_null(), "{again}");

    // A glyph that is no ligature is refused in plain words.
    let (success, refused) = run(&ds, &["glyph", "redraw-ligature", "s"]);
    assert!(!success, "{refused}");
    assert_eq!(refused["error"]["code"], "validation", "{refused}");
}

/// A ligature reshaped on purpose is not stale. The hand edit records its
/// letters as they stood (`ligature_by_hand`). `ligature_stale` names only a
/// letter that was drawn again after that, and says which one. The CLI owns
/// this test because the mark and the remark belong to the CLI; the apps show
/// the same review.
#[test]
fn a_ligature_edited_on_purpose_is_stale_only_for_a_letter_drawn_again_since() {
    let (_dir, ds) = cursive_font();
    ok(&ds, &["glyph", "new", "s_s", "--ligature-of", "s,s"]);
    let lig = glyph(&ds, "s_s");
    assert_eq!(lig["ligature_by_hand"], Value::Null, "composed: {lig}");

    // The second part is reshaped on purpose. The ligature is the person's,
    // in step with `s` as it stands, and nothing is stale.
    let mut strokes = lig["strokes"].clone();
    let p2_entry = strokes
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["id"] == "p2-entry")
        .expect("the second s's entry");
    p2_entry["skeleton"] = json!("M 400 30 C 480 200 470 340 550 510");
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "s_s",
            "--strokes",
            &strokes.to_string(),
        ],
    );
    let edited = glyph(&ds, "s_s");
    assert_eq!(edited["composed"], false, "{edited}");
    let s_drawing = edited["ligature_by_hand"]["letter_drawings"]["s"].clone();
    assert!(s_drawing.is_string(), "{edited}");
    assert!(findings(&ds, "s_s", "ligature_stale").is_empty());
    // A note or a kern does not redraw the letter, so still nothing is stale.
    ok(&ds, &["kern", "set", "s", "s", "-20"]);
    assert!(findings(&ds, "s_s", "ligature_stale").is_empty());

    // The letter is drawn again after the edit. The ligature fell behind it,
    // and the remark says so and names the letter.
    set_stroke(
        &ds,
        "s",
        "body",
        "M 150 510 C 220 400 250 320 240 200 C 237.4 125 235 25 160 25 C 122.7 25 113.9 61.5 90 90 C 170.3 43.6 260.4 -41 320 30",
    );
    let stale = findings(&ds, "s_s", "ligature_stale");
    assert_eq!(stale.len(), 2, "{stale:?}");
    assert!(
        stale[0]["message"]
            .as_str()
            .unwrap()
            .starts_with("`s` was drawn again after this ligature was last edited"),
        "{stale:?}"
    );
    assert_eq!(
        glyph(&ds, "s_s")["ligature_by_hand"]["letter_drawings"]["s"],
        s_drawing,
        "the mark keeps the letter as it stood"
    );

    // After another hand edit, the ligature is in step with the letter as it
    // is now.
    ok(&ds, &["glyph", "set-advance", "s_s", "--advance", "900"]);
    assert_eq!(
        findings(&ds, "s_s", "ligature_stale").len(),
        2,
        "spacing is no edit"
    );
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "s_s",
            "--strokes",
            &strokes.to_string(),
        ],
    );
    assert_ne!(
        glyph(&ds, "s_s")["ligature_by_hand"]["letter_drawings"]["s"],
        s_drawing
    );
    assert!(findings(&ds, "s_s", "ligature_stale").is_empty());

    // Once it is drawn again from its letters, it follows them, and the mark
    // goes away.
    ok(&ds, &["glyph", "redraw-ligature", "s_s"]);
    let fresh = glyph(&ds, "s_s");
    assert_eq!(fresh["composed"], true, "{fresh}");
    assert_eq!(fresh["ligature_by_hand"], Value::Null, "{fresh}");
    assert!(findings(&ds, "s_s", "ligature_stale").is_empty());
}

/// A ligature drawn by hand before loveletter kept the mark carries no mark.
/// It may come from another tool, or from a font saved by an older build. It
/// counts as in step with its letters as they stand, so nothing is stale.
/// That holds until a letter is drawn again; the redraw marks the ligature
/// with the letter as it was. Undoing that redraw puts back the letter that
/// the mark records, so nothing is stale again.
#[test]
fn a_ligature_with_no_mark_is_in_step_until_a_letter_is_drawn_again() {
    let (_dir, ds) = cursive_font();
    ok(&ds, &["glyph", "new", "s_s", "--ligature-of", "s,s"]);
    // A width of its own makes the ligature the person's own. There is no
    // mark, because spacing is not an edit to the drawing, and the ligature
    // is the person's as it stands.
    ok(&ds, &["glyph", "set-advance", "s_s", "--advance", "700"]);
    let lig = glyph(&ds, "s_s");
    assert_eq!(lig["composed"], false, "{lig}");
    assert_eq!(lig["ligature_by_hand"], Value::Null, "{lig}");
    assert!(findings(&ds, "s_s", "ligature_stale").is_empty());

    let before = glyph(&ds, "s")["strokes"].clone();
    set_stroke(
        &ds,
        "s",
        "body",
        "M 150 510 C 220 400 250 320 240 200 C 237.4 125 235 25 160 25 C 122.7 25 113.9 61.5 90 90 C 170.3 43.6 260.4 -41 320 30",
    );
    assert_eq!(findings(&ds, "s_s", "ligature_stale").len(), 2);
    let marked = glyph(&ds, "s_s");
    assert!(
        marked["ligature_by_hand"]["letter_drawings"]["s"].is_string(),
        "marked with s as it was: {marked}"
    );
    let latest = ok(&ds, &["history"])["entries"][0]["id"].to_string();
    ok(&ds, &["undo", "--id", &latest]);
    assert_eq!(glyph(&ds, "s")["strokes"], before);
    assert!(findings(&ds, "s_s", "ligature_stale").is_empty());
    ok(&ds, &["redo", "--id", &latest]);
    assert_eq!(findings(&ds, "s_s", "ligature_stale").len(), 2);
}

#[test]
fn a_round_top_standing_proud_of_the_flag_it_leaves_is_a_shoulder_lump_its_fix_clears() {
    // Lords Connected's r: one stroke climbs to the shoulder and comes back
    // down over itself, and the flag leaves from the turn. The pointed pen
    // rounds the turn over as wide as the downstroke, while the flag leaves
    // it thinner. So the round top stands proud of the flag, with a neck on
    // that side only. This is the lump that the owner saw at display sizes.
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Demo", "--template", "latin-basic"])
        .output()
        .unwrap();
    assert!(out.status.success(), "font new failed: {out:?}");
    let ds = dir.path().join("Demo.designspace");
    let pen = r#"{"shape":"pointed","width":85,"hairline":0.3}"#;
    ok(&ds, &["font", "set-style", "--pen", pen]);
    let r = r#"[
        {"id":"entry","role":"stem","skeleton":"M-5 24 C110 161 134 380 130 470 C129 345 130 275 130 150","start":{"kind":"butt"}},
        {"id":"flag","role":"stem","skeleton":"M130 470 C106 486 78 496 50 492 C30 489 18 474 20 458","start":{"kind":"butt"},"end":{"kind":"round"}},
        {"id":"exit","role":"stem","skeleton":"M130 150 C130 89 195 -18 240 36","end":{"kind":"round"}}
    ]"#;
    ok(&ds, &["glyph", "set-skeleton", "r", "--strokes", r]);
    let shoulder = |ds: &Path| -> Vec<Value> {
        findings(ds, "r", "junction_bump")
            .into_iter()
            .filter(|f| {
                f["message"]
                    .as_str()
                    .unwrap()
                    .contains("where `flag` leaves the turn of `entry`")
            })
            .collect()
    };
    let [lump] = &shoulder(&ds)[..] else {
        panic!(
            "one shoulder lump: {:?}",
            findings(&ds, "r", "junction_bump")
        );
    };
    let message = lump["message"].as_str().unwrap();
    assert!(message.contains("a lump on the shoulder"), "{message}");
    // The fix moves the flag's start out to the round top's edge.
    let fix = lump["fix"].as_str().unwrap();
    let (_, to) = fix
        .split_once(" to (")
        .unwrap_or_else(|| panic!("no point in {fix}"));
    let (to, _) = to.split_once(')').unwrap();
    let (x, y) = to.split_once(", ").unwrap();
    assert!(
        fix.starts_with("glyph set-skeleton r with `flag`'s start moved"),
        "{fix}"
    );
    set_stroke(
        &ds,
        "r",
        "flag",
        &format!("M{x} {y} C106 486 78 496 50 492 C30 489 18 474 20 458"),
    );
    assert!(shoulder(&ds).is_empty(), "{:?}", shoulder(&ds));
}
