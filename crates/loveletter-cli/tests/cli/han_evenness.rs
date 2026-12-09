//! CLI blackbox tests: loveletter checks a Han set for evenness.
//!
//! - `glyph measure` reports an ideograph's face, colour and centre as
//!   fractions of the em.
//! - `font review` reports `face_off`, `too_dense`, `too_light` and
//!   `inner_space_closed` against the rest of the set, each with its command.
//! - `font score` and `prompt` include an evenness line. When the set is far
//!   off, they name it as the first thing in the way.
//! - `font even` levels the colour in one undo step, and a second run
//!   changes nothing. It also corrects a glyph that a person made dense by
//!   hand with `glyph set-pen-scale`.
//! - `font even` never raises a share that a person set as the most
//!   (`glyph set-pen-scale --at-most`), and the review does not ask to.
//! - A font that chose one pen for its ideographs (`font weight-policy
//!   one-pen`) is not asked for an even colour: the review reports no dark
//!   or light spot, `font score` no uneven colour, and `font even` refuses.
//!   The choice reaches every style of the family, and undo takes it back.
//! - Choosing one pen removes, in the same undo step, every pen scale that
//!   an ideograph stores, in every style. It keeps the most that a person
//!   set and a pen of a glyph's own, and lists both with their commands.
//! - Under one pen, the review reports an ideograph drawn with a stored pen
//!   scale or a pen of its own (`off_one_pen`), with the command that brings
//!   it back to the style's pen. A most that a person set gets no remark,
//!   and a crowded ideograph is sent to a most, not to a plain scale.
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
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A Han font with every ideograph accepted and drawn against the grain, so
/// `font even` has a set to level. (A placeholder is the template's drawing
/// and is left alone.) cjk-basic arrives level: each character is at the
/// share of the pen that `font even` gives it. So each share is first
/// mirrored about the whole pen (the light drawn lighter, the dense
/// heavier), as one change.
fn han_font() -> (tempfile::TempDir, PathBuf) {
    let (dir, ds) = crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    let shown = ok(&ds, &["glyph", "show", "--all", "--fields", "pen_scale"]);
    let turned: Vec<Value> = shown["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| &g["glyph"])
        .filter(|g| g["pen_scale"].is_number())
        .map(|g| {
            let share = (2.0 - g["pen_scale"].as_f64().unwrap()).clamp(0.8, 1.25);
            serde_json::json!({"op": "set_pen_scale", "glyph": g["name"], "scale": share})
        })
        .collect();
    assert!(turned.len() > 500, "cjk-basic carries its shares");
    // The ops go in on stdin: as one argument they would run past the 32,767
    // characters that a Windows command line holds.
    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["batch", "--ops", "-"])
        .write_stdin(Value::Array(turned).to_string())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    (dir, ds)
}

fn findings(review: &Value, glyph: &str) -> Vec<Value> {
    review["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["glyph"] == glyph)
        .flat_map(|g| g["findings"].as_array().unwrap().clone())
        .collect()
}

fn coded(review: &Value, code: &str) -> Vec<(String, Value)> {
    review["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| {
            g["findings"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f["code"] == code)
                .map(|f| (g["glyph"].as_str().unwrap().to_owned(), f.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn pen_scale(ds: &Path, name: &str) -> Option<f64> {
    ok(ds, &["glyph", "show", name])["glyph"]["pen_scale"].as_f64()
}

/// The id of the latest change that is still applied.
fn latest_applied(ds: &Path) -> String {
    ok(ds, &["history"])["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string()
}

/// Undo the latest change, named by its id, as an agent does.
fn undo_latest(ds: &Path) {
    ok(ds, &["undo", "--id", &latest_applied(ds)]);
}

fn history_len(ds: &Path) -> usize {
    ok(ds, &["history"])["entries"].as_array().unwrap().len()
}

#[test]
fn an_ideograph_is_measured_and_the_set_reviewed_for_evenness() {
    let (_dir, ds) = han_font();

    // 口 is a box: its face is enclosed and smaller than a full character's
    // face. 一 is a bar, and its centre is its one stroke.
    let han = ok(&ds, &["glyph", "measure", "uni53E3"])["han"].clone();
    assert_eq!(han["boxy"], true, "{han}");
    let (w, h) = (
        han["face_width"].as_f64().unwrap(),
        han["face_height"].as_f64().unwrap(),
    );
    assert!(w > 0.5 && w < 0.9 && h > 0.5 && h < 0.9, "{han}");
    assert!(han["ink"].as_f64().unwrap() > 0.0, "{han}");
    assert!(han["inner_space"].as_f64().unwrap() > 0.9, "{han}");
    let bar = ok(&ds, &["glyph", "measure", "uni4E00"])["han"].clone();
    assert_eq!(bar["boxy"], false, "{bar}");
    assert!(bar["face_height"].as_f64().unwrap() < 0.2, "{bar}");
    // A Latin letter has no Han measure.
    let latin = ok(&ds, &["glyph", "measure", "uni3002"]);
    assert!(latin["han"].is_null(), "{latin}");

    // The template's set is uneven: the review reports where, each with a
    // command.
    let review = ok(&ds, &["font", "review"]);
    let dense = coded(&review, "too_dense");
    let light = coded(&review, "too_light");
    let faces = coded(&review, "face_off");
    assert!(!dense.is_empty() && !light.is_empty() && !faces.is_empty());
    // Each finding names its command. That is the share that levels it, or
    // the redraw where that share would crack the drawing.
    let mut by_pen = 0;
    for (glyph, f) in dense.iter().chain(&light) {
        assert_eq!(f["severity"], "medium", "{f}");
        let fix = f["fix"].as_str().unwrap();
        if fix.starts_with(&format!("redraw {glyph}:")) {
            assert!(
                f["message"]
                    .as_str()
                    .unwrap()
                    .contains("cracks its drawing"),
                "{f}"
            );
            continue;
        }
        by_pen += 1;
        assert!(
            fix.starts_with(&format!("glyph set-pen-scale {glyph} --scale ")),
            "{fix}"
        );
        assert!(fix.contains("or font even"), "{fix}");
        assert!(
            f["message"]
                .as_str()
                .unwrap()
                .contains("of its em cell in ink"),
            "{f}"
        );
    }
    assert!(
        by_pen > 0,
        "most spots are the pen's to level: {dense:?} {light:?}"
    );
    // 口 looks small beside the set. The fix scales its skeleton to the face
    // that a box has in the set.
    let small = findings(&review, "uni53E3");
    let face = small
        .iter()
        .find(|f| f["code"] == "face_off")
        .unwrap_or_else(|| panic!("口 is small: {small:?}"));
    assert!(
        face["message"]
            .as_str()
            .unwrap()
            .contains("small character"),
        "{face}"
    );
    assert!(
        face["message"].as_str().unwrap().contains("less for a box"),
        "{face}"
    );
    assert!(
        face["fix"]
            .as_str()
            .unwrap()
            .starts_with("glyph set-skeleton uni53E3 --strokes '["),
        "{face}"
    );
    for (_, f) in coded(&review, "inner_space_closed") {
        assert_eq!(f["severity"], "low", "{f}");
        assert!(f["message"].as_str().unwrap().contains("中宫"), "{f}");
    }
}

#[test]
fn the_score_judges_the_set_and_names_an_uneven_colour_first() {
    let (_dir, ds) = han_font();
    let score = ok(&ds, &["font", "score"]);
    let e = &score["evenness"];
    assert!(e["glyphs"].as_u64().unwrap() > 600, "{e}");
    assert!(e["full"].as_u64().unwrap() > 500, "{e}");
    assert_eq!(e["colour_spread_limit"], 0.2);
    assert_eq!(e["face_spread_limit"], 0.07);
    assert_eq!(e["face_band"], serde_json::json!([0.9, 0.92]));
    assert!(e["colour_spread"].as_f64().unwrap() > 0.25, "{e}");
    assert_eq!(e["even"], false);
    assert!(e["boxy"].as_u64().unwrap() > 5, "{e}");
    assert_eq!(e["darkest"]["char"], "置", "{e}");
    assert!(e["lightest"]["value"].as_f64().unwrap() < e["darkest"]["value"].as_f64().unwrap());
    // Far off: the set is the first thing in the way, and one command levels
    // it.
    assert_eq!(score["blocker"]["fix"], "font even", "{score}");
    assert!(
        score["line"]
            .as_str()
            .unwrap()
            .starts_with("Not done: the colour of the han set is uneven: spread"),
        "{score}"
    );
    // The briefing includes the same line.
    let prompt = ok(&ds, &["prompt"]);
    let text = prompt["prompt"].as_str().unwrap();
    assert!(
        text.contains("- Evenness of han (") && text.contains("uneven (at most 0.2)"),
        "{text}"
    );
    assert_eq!(prompt["score"]["evenness"], *e);
    // A Latin font has no Han set to check.
    let latin = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(latin.path())
        .args(["--family", "Demo"])
        .assert()
        .success();
    let demo = latin.path().join("Demo.designspace");
    assert!(ok(&demo, &["font", "score"])["evenness"].is_null());
    let refused = run(&demo, &["font", "even"]);
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["error"]["code"], "validation", "{refused}");
    assert!(
        refused["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("cjk-basic"),
        "{refused}"
    );
}

#[test]
fn font_even_levels_the_colour_in_one_undo_step_and_a_second_run_changes_nothing() {
    let (_dir, ds) = han_font();
    let before = ok(&ds, &["font", "score"])["evenness"].clone();
    let entries = history_len(&ds);

    let shares_before = (
        pen_scale(&ds, before["darkest"]["glyph"].as_str().unwrap()),
        pen_scale(&ds, before["lightest"]["glyph"].as_str().unwrap()),
    );
    let evened = ok(&ds, &["font", "even"]);
    let set = evened["evened"].as_array().unwrap();
    assert!(set.len() > 500, "{}", set.len());
    assert!(
        evened["spread_after"].as_f64().unwrap() < evened["spread_before"].as_f64().unwrap(),
        "{evened}"
    );
    assert_eq!(evened["target"], before["colour"], "{evened}");
    assert!(evened["left"].as_array().unwrap().is_empty(), "{evened}");
    for e in set {
        let to = e["to"].as_f64().unwrap();
        // A share may go below the ink band when the narrowest white needs
        // it (see `han_evenness::WHITE_SCALE_FLOOR`), but never lighter than
        // the band's ceiling.
        assert!((0.45..=1.25).contains(&to), "{e}");
        assert_ne!(e["from"], e["to"], "{e}");
        assert_eq!(to, (to * 1000.0).round() / 1000.0, "{e}");
    }
    // One undo step for the whole set, named for what it did (the history
    // lists the newest change first).
    assert_eq!(history_len(&ds), entries + 1);
    let newest = ok(&ds, &["history"])["entries"][0].clone();
    assert_eq!(
        newest["summary"],
        format!("even the colour of {} ideographs", set.len()),
        "{newest}"
    );
    // The darkest character got a lighter pen, the lightest a heavier one.
    let darkest = before["darkest"]["glyph"].as_str().unwrap();
    let lightest = before["lightest"]["glyph"].as_str().unwrap();
    // The darkest got a lighter pen and the lightest a heavier one. How far
    // the dark one goes depends on the white, so the test checks only
    // "thinner".
    let dark_now = pen_scale(&ds, darkest).unwrap();
    let light_now = pen_scale(&ds, lightest).unwrap();
    assert!(dark_now < shares_before.0.unwrap(), "{dark_now}");
    assert!(light_now > shares_before.1.unwrap(), "{light_now}");
    // The score reflects it: the colour is even enough, and the pen findings
    // are gone.
    let after = ok(&ds, &["font", "score"]);
    assert!(
        after["evenness"]["colour_spread"].as_f64().unwrap()
            < before["colour_spread"].as_f64().unwrap()
    );
    assert_ne!(after["blocker"]["fix"], "font even", "{after}");
    // Nothing that the pen can level is left light or dark. What is left
    // needs a change to the drawing. A share that would level it opens a
    // crack (two strokes parting, or a white between parts closing), and
    // `font even` took it back. So the review names a redraw, not a share.
    let review = ok(&ds, &["font", "review"]);
    for code in ["too_dense", "too_light"] {
        let by_pen: Vec<_> = coded(&review, code)
            .into_iter()
            .filter(|(_, f)| !f["fix"].as_str().unwrap().starts_with("redraw "))
            .collect();
        assert!(by_pen.is_empty(), "{code} the pen could level: {by_pen:?}");
    }

    // Run again: nothing to set, nothing in the history.
    let again = ok(&ds, &["font", "even"]);
    assert_eq!(again["reply"], "unchanged", "{again}");
    assert!(again["evened"].as_array().unwrap().is_empty(), "{again}");
    assert_eq!(history_len(&ds), entries + 1);

    // One undo takes the whole set back: an agent names the change by id.
    let id = newest["id"].as_u64().unwrap().to_string();
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(pen_scale(&ds, darkest), shares_before.0);
    assert_eq!(pen_scale(&ds, lightest), shares_before.1);
}

#[test]
fn a_glyph_made_dense_by_hand_is_named_with_the_share_that_levels_it() {
    let (_dir, ds) = han_font();
    ok(&ds, &["font", "even"]);
    // 中 at twice the pen is a dark spot. The review reports it and names
    // the share that brings it back, and `font even` sets just that one.
    ok(&ds, &["glyph", "set-pen-scale", "uni4E2D", "--scale", "2"]);
    assert_eq!(pen_scale(&ds, "uni4E2D"), Some(2.0));
    let review = ok(&ds, &["glyph", "review", "uni4E2D"]);
    let dense = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == "too_dense")
        .unwrap_or_else(|| panic!("{review}"))
        .clone();
    let fix = dense["fix"].as_str().unwrap();
    let share: f64 = fix
        .strip_prefix("glyph set-pen-scale uni4E2D --scale ")
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("{fix}"));
    // 中 is a light character, so the share that levels it is the band's
    // heavier edge, well under the 2 set by hand: the band holds.
    assert!((0.8..=1.25).contains(&share), "{fix}");
    let again = ok(&ds, &["font", "even"]);
    let set = again["evened"].as_array().unwrap();
    assert_eq!(set.len(), 1, "{again}");
    assert_eq!(set[0]["glyph"], "uni4E2D");
    assert_eq!(set[0]["from"], 2.0);
    let levelled = pen_scale(&ds, "uni4E2D").unwrap();
    assert!(
        (levelled - share).abs() <= 0.05,
        "{levelled} against {share}"
    );
    // The whole pen is no scale at all.
    ok(&ds, &["glyph", "set-pen-scale", "uni4E2D", "--scale", "1"]);
    assert_eq!(pen_scale(&ds, "uni4E2D"), None);
}

#[test]
fn a_heavier_style_levels_its_colour_again_for_its_own_pen() {
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[&["glyph", "derive", "--all"], &["font", "even"]],
    );
    // Shares levelled for the Regular's pen crowd a Bold's pen. Adding the
    // Bold style levels them again for its own pen.
    let bold = ok(&ds, &["font", "add-style", "Bold"]);
    assert!(bold["han_evened"].as_u64().unwrap() > 0, "{bold}");
    // The heavier pen respaces the alphabet, but an ideograph keeps the em.
    let zhong = ok(&ds, &["--in-style", "Bold", "glyph", "show", "uni4E2D"]);
    assert_eq!(zhong["glyph"]["advance"], 1000.0, "{zhong}");
    // Levelled there, a second run in the Bold changes nothing.
    let again = ok(&ds, &["--in-style", "Bold", "--dry-run", "font", "even"]);
    assert!(again["evened"].as_array().unwrap().is_empty(), "{again}");
}

#[test]
fn font_even_never_raises_a_pen_scale_set_as_the_most() {
    let (_dir, ds) = han_font();
    // The fixture wrote its shares as `set_pen_scale` ops without `at_most`,
    // as a build from before the mark wrote them. Its history still reads,
    // and a share set that way may move either way.
    let fixture = latest_applied(&ds);
    let plan = ok(&ds, &["--dry-run", "font", "even"]);
    let target = plan["target"].as_f64().unwrap();
    // Each glyph that the run would raise, with its share and whether the
    // review calls it a light spot (a quarter under the set's colour).
    let raised: Vec<(String, f64, bool)> = plan["evened"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["to"].as_f64().unwrap() - e["from"].as_f64().unwrap() > 0.05)
        .map(|e| {
            (
                e["glyph"].as_str().unwrap().to_owned(),
                e["from"].as_f64().unwrap(),
                e["ink_before"].as_f64().unwrap() < target * 0.75,
            )
        })
        .collect();
    let (marked, most, _) = raised
        .iter()
        .find(|(_, _, light)| *light)
        .cloned()
        .unwrap_or_else(|| panic!("no light spot to raise: {plan}"));
    let (free, free_from, _) = raised
        .iter()
        .find(|(name, _, _)| *name != marked)
        .cloned()
        .unwrap_or_else(|| panic!("{plan}"));
    // Before the mark, the review asks for a heavier share.
    let asks = |review: &Value| {
        review["findings"].as_array().unwrap().iter().any(|f| {
            f["code"] == "too_light"
                && f["fix"]
                    .as_str()
                    .unwrap()
                    .starts_with("glyph set-pen-scale ")
        })
    };
    let review = ok(&ds, &["glyph", "review", &marked]);
    assert!(asks(&review), "{review}");

    // A person sets the share as the most the glyph may be drawn at, below
    // what `font even` would choose. The reply and `glyph show` say so.
    let most_text = most.to_string();
    let set = ok(
        &ds,
        &[
            "glyph",
            "set-pen-scale",
            &marked,
            "--scale",
            &most_text,
            "--at-most",
        ],
    );
    assert_eq!(set["glyph"]["pen_scale_at_most"], true, "{set}");
    let shown = ok(&ds, &["glyph", "show", &marked])["glyph"].clone();
    assert_eq!(shown["pen_scale_at_most"], true, "{shown}");
    assert_eq!(shown["pen_scale"].as_f64(), Some(most), "{shown}");
    // An older build cannot keep the mark, so the font is saved in the
    // format that has it.
    let info = ok(&ds, &["font", "info"]);
    assert_eq!(
        info["format"]["written"],
        crate::format_number::newest(),
        "{info}"
    );
    // The review no longer asks to raise it.
    let review = ok(&ds, &["glyph", "review", &marked]);
    assert!(!asks(&review), "{review}");

    // `font even` raises the unmarked glyph as before and keeps the marked
    // one at its most, listed under `held_at_most`, not as a drawing to
    // change.
    let evened = ok(&ds, &["font", "even"]);
    assert_eq!(pen_scale(&ds, &marked), Some(most), "{evened}");
    assert!(
        pen_scale(&ds, &free).unwrap() > free_from + 0.05,
        "{evened}"
    );
    let named = |list: &str| {
        evened[list]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["glyph"] == marked.as_str())
    };
    assert!(named("held_at_most"), "{evened}");
    assert!(!named("evened") && !named("held"), "{evened}");
    let shown = ok(&ds, &["glyph", "show", &marked])["glyph"].clone();
    assert_eq!(shown["pen_scale_at_most"], true, "{shown}");
    // A second run keeps it there too.
    let again = ok(&ds, &["font", "even"]);
    assert_eq!(again["reply"], "unchanged", "{again}");

    // Undo takes back the run, then the mark.
    undo_latest(&ds);
    assert!(pen_scale(&ds, &free).unwrap() < free_from + 0.05);
    undo_latest(&ds);
    let shown = ok(&ds, &["glyph", "show", &marked])["glyph"].clone();
    assert_eq!(shown["pen_scale_at_most"], false, "{shown}");

    // A plain `--scale` clears the mark, and `font even` may raise the
    // share again.
    ok(
        &ds,
        &[
            "glyph",
            "set-pen-scale",
            &marked,
            "--scale",
            &most_text,
            "--at-most",
        ],
    );
    ok(
        &ds,
        &["glyph", "set-pen-scale", &marked, "--scale", &most_text],
    );
    let shown = ok(&ds, &["glyph", "show", &marked])["glyph"].clone();
    assert_eq!(shown["pen_scale_at_most"], false, "{shown}");
    ok(&ds, &["font", "even"]);
    assert!(pen_scale(&ds, &marked).unwrap() > most + 0.05);

    // Undo the run and both settings, then the fixture's own change, which
    // was written without the field.
    for _ in 0..3 {
        undo_latest(&ds);
    }
    assert_eq!(latest_applied(&ds), fixture);
    undo_latest(&ds);
}

/// The number of dark and light spots that the review reports.
fn spots(review: &Value) -> usize {
    coded(review, "too_dense").len() + coded(review, "too_light").len()
}

#[test]
fn a_font_that_chose_one_pen_is_not_asked_for_an_even_colour() {
    let (_dir, ds) = han_font();
    // Choosing one pen removes the stored pen scales and draws those
    // ideographs again. They are removed first here, so that the choice
    // changes only what the review asks.
    ok(&ds, &["font", "even", "--follow-structure"]);
    // A font that never chose aims at an even colour, within the band that
    // `font even` keeps each ideograph in, and the review checks the colour.
    let shown = ok(&ds, &["font", "weight-policy"]);
    assert_eq!(shown["policy"], "even_colour", "{shown}");
    assert_eq!(shown["band"], serde_json::json!([0.8, 1.25]), "{shown}");
    assert_eq!(shown["colour_checks"], true, "{shown}");
    assert!(
        shown.get("reply").is_none(),
        "showing changes nothing: {shown}"
    );
    let before = ok(&ds, &["font", "review"]);
    let uneven = spots(&before);
    assert!(uneven > 0, "the fixture's colour is uneven");
    let faces = coded(&before, "face_off").len();
    let entries = history_len(&ds);

    // A dry run reports the policy that it would choose, and writes nothing.
    let dry = ok(&ds, &["--dry-run", "font", "weight-policy", "one-pen"]);
    assert_eq!(dry["policy"], "one_pen", "{dry}");
    assert_eq!(history_len(&ds), entries);
    assert_eq!(ok(&ds, &["font", "weight-policy"])["policy"], "even_colour");

    // Choosing one pen is one undo step, and choosing it again changes nothing.
    let chosen = ok(&ds, &["font", "weight-policy", "one-pen"]);
    assert_eq!(chosen["policy"], "one_pen", "{chosen}");
    assert!(chosen["band"].is_null(), "{chosen}");
    assert_eq!(chosen["colour_checks"], false, "{chosen}");
    assert!(
        chosen["next_step"]
            .as_str()
            .unwrap()
            .contains("font weight-policy even-colour"),
        "{chosen}"
    );
    assert_eq!(history_len(&ds), entries + 1);
    let newest = ok(&ds, &["history"])["entries"][0].clone();
    assert_eq!(
        newest["summary"], "draw every ideograph with one pen",
        "{newest}"
    );
    let again = ok(&ds, &["font", "weight-policy", "one-pen"]);
    assert_eq!(again["reply"], "unchanged", "{again}");
    assert_eq!(history_len(&ds), entries + 1);
    // An older build would drop the choice, so the font needs format 25.
    let info = ok(&ds, &["font", "info"]);
    assert_eq!(
        info["format"]["written"],
        crate::format_number::newest(),
        "{info}"
    );

    // The review asks for no even colour, and keeps every other remark.
    let after = ok(&ds, &["font", "review"]);
    assert_eq!(spots(&after), 0, "{:?}", coded(&after, "too_dense"));
    assert_eq!(coded(&after, "face_off").len(), faces);
    for (glyph, f) in coded(&after, "crowded_strokes") {
        let fix = f["fix"].as_str().unwrap();
        assert!(!fix.contains("font even"), "{glyph}: {fix}");
    }
    // `font score` names no uneven colour either.
    let score = ok(&ds, &["font", "score"]);
    assert_eq!(score["evenness"]["weight_policy"], "one_pen", "{score}");
    assert_ne!(score["blocker"]["fix"], "font even", "{score}");
    assert!(
        !score["line"]
            .as_str()
            .unwrap()
            .contains("colour of the han set"),
        "{score}"
    );

    // `font even` refuses to undo the choice and says how to change it.
    let refused = run(&ds, &["font", "even"]);
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["error"]["code"], "validation", "{refused}");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("one pen"),
        "{refused}"
    );
    assert!(
        refused["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("`font weight-policy even-colour`"),
        "{refused}"
    );
    // Removing the stored shares agrees with one pen, so it still runs.
    let follow = ok(&ds, &["--dry-run", "font", "even", "--follow-structure"]);
    assert!(follow["evened"].is_array(), "{follow}");

    // Undo takes the choice back, and the review asks for the colour again.
    undo_latest(&ds);
    assert_eq!(ok(&ds, &["font", "weight-policy"])["policy"], "even_colour");
    assert_eq!(spots(&ok(&ds, &["font", "review"])), uneven);
}

#[test]
fn the_weight_policy_is_the_familys_choice() {
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["font", "add-style", "Bold", "--weight", "keep"]],
    );
    let chosen = ok(&ds, &["font", "weight-policy", "one-pen"]);
    assert_eq!(chosen["policy"], "one_pen", "{chosen}");
    let bold = ok(&ds, &["--in-style", "Bold", "font", "weight-policy"]);
    assert_eq!(bold["policy"], "one_pen", "{bold}");
    // Choosing even colour in the Bold reaches the Regular too.
    ok(
        &ds,
        &["--in-style", "Bold", "font", "weight-policy", "even-colour"],
    );
    let regular = ok(&ds, &["font", "weight-policy"]);
    assert_eq!(regular["policy"], "even_colour", "{regular}");
}

/// Whether `c` is in a block of Han characters: the unified ideographs and
/// their extensions, the compatibility ideographs and the radicals.
fn is_han(c: char) -> bool {
    matches!(
        u32::from(c),
        0x2E80..=0x2FDF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x323AF
    )
}

/// Whether `name` is a form of an ideograph that has no code point of its
/// own, named after the ideograph (`uni7AF9.top`, the top form of 竹).
fn form_of_an_ideograph(name: &str) -> bool {
    name.split_once('.')
        .and_then(|(base, _)| base.strip_prefix("uni"))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .and_then(char::from_u32)
        .is_some_and(is_han)
}

/// The ideographs, and the forms of them without a code point, whose pen
/// scale `glyph show` reports, each with its scale.
fn stored_scales(ds: &Path, style: Option<&str>) -> std::collections::BTreeMap<String, f64> {
    let mut args = vec![];
    if let Some(style) = style {
        args.extend(["--in-style", style]);
    }
    args.extend(["glyph", "show", "--all", "--fields", "pen_scale,unicodes"]);
    ok(ds, &args)["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| &g["glyph"])
        .filter(|g| {
            let han = g["unicodes"].as_array().is_some_and(|u| {
                u.iter()
                    .filter_map(|c| c.as_str()?.chars().next())
                    .any(is_han)
            });
            let coded = g["unicodes"].as_array().is_some_and(|u| !u.is_empty());
            han || (!coded && form_of_an_ideograph(g["name"].as_str().unwrap_or_default()))
        })
        .filter_map(|g| Some((g["name"].as_str()?.to_owned(), g["pen_scale"].as_f64()?)))
        .collect()
}

#[test]
fn choosing_one_pen_removes_the_stored_pen_scales_in_the_same_undo_step() {
    let (_dir, ds) = han_font();
    // A person marks 口 as drawn at most 0.9 of the pen, and gives 日 a pen
    // of its own. Both stay through the choice.
    ok(
        &ds,
        &[
            "glyph",
            "set-pen-scale",
            "uni53E3",
            "--scale",
            "0.9",
            "--at-most",
        ],
    );
    let own = r#"{"shape":"round","width":60}"#;
    ok(&ds, &["glyph", "set-pen", "uni65E5", "--pen", own]);
    let before = stored_scales(&ds, None);
    let stray: Vec<&String> = before.keys().filter(|n| *n != "uni53E3").collect();
    assert!(stray.len() > 500, "the fixture levelled its set");
    // Forms without a code point (uni4343.left) keep scales too: characters
    // place them whole, with their own pen.
    assert!(stray.iter().any(|n| n.contains('.')), "{stray:?}");
    let entries = history_len(&ds);

    // A dry run lists every scale that it would remove, and writes nothing.
    let dry = ok(&ds, &["--dry-run", "font", "weight-policy", "one-pen"]);
    let would: Vec<&str> = dry["cleared"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(would.len(), stray.len(), "{would:?}");
    assert!(!would.contains(&"uni53E3"), "a most stays");
    // A radical (⺮, U+2EAE) and a form without a code point (uni7AF9.top,
    // the ⺮ over a character) lose their scales too.
    for part in ["uni2EAE", "uni7AF9.top"] {
        assert!(would.contains(&part), "{part} in {would:?}");
    }
    assert_eq!(history_len(&ds), entries);
    assert_eq!(stored_scales(&ds, None), before);

    // Choosing one pen removes them as one undo step, under the choice's name.
    let chosen = ok(&ds, &["font", "weight-policy", "one-pen"]);
    assert_eq!(chosen["policy"], "one_pen", "{chosen}");
    assert_eq!(chosen["cleared"].as_array().unwrap().len(), stray.len());
    let first = &chosen["cleared"][0];
    assert_eq!(
        first["pen_scale"].as_f64(),
        before.get(first["glyph"].as_str().unwrap()).copied(),
        "{first}"
    );
    assert_eq!(history_len(&ds), entries + 1);
    let newest = ok(&ds, &["history"])["entries"][0].clone();
    assert_eq!(
        newest["summary"], "draw every ideograph with one pen",
        "{newest}"
    );
    let after = stored_scales(&ds, None);
    assert_eq!(
        after.into_iter().collect::<Vec<_>>(),
        [("uni53E3".to_owned(), 0.9)],
        "only the most that a person set is left"
    );

    // The reply names the pens that a person set, each with the command
    // that draws the glyph with the style's pen.
    let off = chosen["off_the_pen"].as_array().unwrap();
    let kind_of = |name: &str| {
        off.iter()
            .find(|o| o["glyph"] == name)
            .unwrap_or_else(|| panic!("{name} in {off:?}"))
            .clone()
    };
    let most = kind_of("uni53E3");
    assert_eq!(most["kind"], "at_most", "{most}");
    assert_eq!(
        most["fix"], "glyph set-pen-scale uni53E3 --scale 1",
        "{most}"
    );
    let own_pen = kind_of("uni65E5");
    assert_eq!(own_pen["kind"], "own_pen", "{own_pen}");
    assert_eq!(own_pen["pen_width"], 60.0, "{own_pen}");
    assert_eq!(own_pen["fix"], "glyph clear-pen uni65E5", "{own_pen}");
    assert_eq!(off.len(), 2, "{off:?}");
    // Showing the policy lists the same pens, and choosing again changes
    // nothing.
    let shown = ok(&ds, &["font", "weight-policy"]);
    assert_eq!(shown["off_the_pen"], chosen["off_the_pen"], "{shown}");
    assert!(shown.get("cleared").is_none(), "{shown}");
    let again = ok(&ds, &["font", "weight-policy", "one-pen"]);
    assert_eq!(again["reply"], "unchanged", "{again}");

    // A scale stored after the choice is listed, and choosing one pen again
    // removes it.
    ok(
        &ds,
        &["glyph", "set-pen-scale", "uni4E00", "--scale", "1.2"],
    );
    let shown = ok(&ds, &["font", "weight-policy"]);
    let left: Vec<&Value> = shown["off_the_pen"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["kind"] == "pen_scale")
        .collect();
    assert_eq!(left.len(), 1, "{shown}");
    assert_eq!(left[0]["glyph"], "uni4E00", "{shown}");
    assert!(
        shown["next_step"]
            .as_str()
            .unwrap()
            .contains("`font weight-policy one-pen` removes the 1 pen scales"),
        "{shown}"
    );
    let removed = ok(&ds, &["font", "weight-policy", "one-pen"]);
    assert_eq!(removed["cleared"][0]["glyph"], "uni4E00", "{removed}");
    assert_eq!(pen_scale(&ds, "uni4E00"), None);
    undo_latest(&ds);

    // Undo puts every scale back, and the choice with them.
    undo_latest(&ds);
    undo_latest(&ds);
    assert_eq!(stored_scales(&ds, None), before);
    assert_eq!(ok(&ds, &["font", "weight-policy"])["policy"], "even_colour");
    assert!(
        ok(&ds, &["font", "weight-policy"])["off_the_pen"]
            .as_array()
            .unwrap()
            .is_empty(),
        "even colour lists no pen as off"
    );
}

#[test]
fn each_style_removes_its_own_pen_scales_when_the_family_chooses_one_pen() {
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[&["font", "add-style", "Bold", "--weight", "keep"]],
    );
    // The Bold keeps pen scales of its own, which the Regular does not have:
    // the Regular alone removes its scales and then aims at an even colour
    // again.
    ok(&ds, &["--only", "font", "weight-policy", "one-pen"]);
    ok(&ds, &["--only", "font", "weight-policy", "even-colour"]);
    assert!(stored_scales(&ds, None).is_empty());
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "glyph",
            "set-pen-scale",
            "uni53E3",
            "--scale",
            "0.85",
        ],
    );
    let bold = stored_scales(&ds, Some("Bold"));
    assert!(bold.contains_key("uni53E3"), "{bold:?}");

    // Choosing one pen in the Regular removes them in the Bold too.
    let chosen = ok(&ds, &["font", "weight-policy", "one-pen"]);
    assert!(chosen.get("cleared").is_none(), "{chosen}");
    // The placeholders keep their template's pen, which accepting them
    // clears: no person set it, so it is not listed as off the pen.
    let one = ok(&ds, &["glyph", "show", "uni4E00"])["glyph"].clone();
    assert_eq!(one["status"], "placeholder", "{one}");
    assert!(
        chosen["off_the_pen"].as_array().unwrap().is_empty(),
        "{chosen}"
    );
    let styles = chosen["reply"]["styles"].to_string();
    assert!(styles.contains("Bold"), "{chosen}");
    assert!(stored_scales(&ds, Some("Bold")).is_empty());
    let shown = ok(&ds, &["--in-style", "Bold", "font", "weight-policy"]);
    assert_eq!(shown["policy"], "one_pen", "{shown}");

    // One undo in the Regular takes the choice back in both styles.
    undo_latest(&ds);
    assert_eq!(stored_scales(&ds, Some("Bold")), bold);
    let shown = ok(&ds, &["--in-style", "Bold", "font", "weight-policy"]);
    assert_eq!(shown["policy"], "even_colour", "{shown}");
}

#[test]
fn a_style_with_nothing_left_still_carries_one_pen_to_a_style_that_keeps_scales() {
    // This is Sea of Love after one pen was chosen there (2026-11-08): the
    // record of the choice reached every style, but only the Regular lost
    // its scales. The Bold kept the scales of its levelling. They sit on its
    // ideographs, on a radical (⺮, U+2EAE) and on forms without a code point
    // (uni7AF9.top, the ⺮ that Sea of Love places whole over 合 in 答).
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[&["font", "add-style", "Bold", "--weight", "keep"]],
    );
    // A scale of 1 is the style's pen, which `set-pen-scale` stores as none.
    let levelled: std::collections::BTreeMap<String, f64> = stored_scales(&ds, Some("Bold"))
        .into_iter()
        .filter(|(_, scale)| *scale != 1.0)
        .collect();
    assert!(
        levelled.len() > 500,
        "the Bold arrives levelled: {levelled:?}"
    );
    for part in ["uni2EAE", "uni7AF9.top"] {
        assert!(levelled.contains_key(part), "{part} in {levelled:?}");
    }
    ok(&ds, &["font", "weight-policy", "one-pen"]);
    // The Bold takes the scales of its levelling back, as an edit of its own.
    let restore: Vec<Value> = levelled
        .iter()
        .map(|(glyph, scale)| serde_json::json!({"op": "set_pen_scale", "glyph": glyph, "scale": scale}))
        .collect();
    batch_in(&ds, "Bold", &restore);
    assert!(stored_scales(&ds, None).is_empty());
    assert_eq!(stored_scales(&ds, Some("Bold")), levelled);
    let bold = ok(&ds, &["--in-style", "Bold", "font", "weight-policy"]);
    assert_eq!(bold["policy"], "one_pen", "{bold}");
    let entries = history_len(&ds);
    let bold_entries = history_len_in(&ds, "Bold");

    // Choosing one pen in the Regular, which has nothing left to remove,
    // reaches the Bold. The Bold removes every scale of its levelling, the
    // radical's and the forms' among them, as one change of the family.
    let chosen = ok(&ds, &["font", "weight-policy", "one-pen"]);
    assert!(chosen.get("cleared").is_none(), "{chosen}");
    let styles = chosen["reply"]["styles"].to_string();
    assert!(styles.contains("Bold"), "{chosen}");
    assert!(stored_scales(&ds, Some("Bold")).is_empty());
    assert_eq!(history_len(&ds), entries + 1);
    assert_eq!(history_len_in(&ds, "Bold"), bold_entries + 1);
    // With nothing left anywhere, choosing it again changes nothing.
    let again = ok(&ds, &["font", "weight-policy", "one-pen"]);
    assert_eq!(again["reply"], "unchanged", "{again}");
    assert_eq!(history_len(&ds), entries + 1);
    assert_eq!(history_len_in(&ds, "Bold"), bold_entries + 1);

    // The undo in the Regular gives the Bold every scale back.
    undo_latest(&ds);
    assert_eq!(stored_scales(&ds, Some("Bold")), levelled);
}

/// Run `ops` as one batch in `style`. The ops go in on stdin, since a
/// levelling of 1,600 scales runs past what a Windows command line holds.
fn batch_in(ds: &Path, style: &str, ops: &[Value]) {
    let out = loveletter()
        .arg("--font")
        .arg(ds)
        .args(["--in-style", style, "batch", "--ops", "-"])
        .write_stdin(Value::Array(ops.to_vec()).to_string())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// How many changes the history of `style` lists.
fn history_len_in(ds: &Path, style: &str) -> usize {
    ok(ds, &["--in-style", style, "history"])["entries"]
        .as_array()
        .unwrap()
        .len()
}

#[test]
fn under_one_pen_the_review_reports_an_ideograph_off_the_styles_pen() {
    let (_dir, ds) = han_font();
    // Under even colour, a pen scale is the levelling: no remark.
    let before = ok(&ds, &["font", "review"]);
    assert!(coded(&before, "off_one_pen").is_empty());

    // One pen, then three pens off it: a stored scale, a pen of its own,
    // and a most that a person set.
    ok(&ds, &["font", "weight-policy", "one-pen"]);
    ok(
        &ds,
        &["glyph", "set-pen-scale", "uni4E00", "--scale", "1.2"],
    );
    let own = r#"{"shape":"round","width":60}"#;
    ok(&ds, &["glyph", "set-pen", "uni65E5", "--pen", own]);
    ok(
        &ds,
        &[
            "glyph",
            "set-pen-scale",
            "uni53E3",
            "--scale",
            "0.9",
            "--at-most",
        ],
    );
    // A form without a code point, which characters place whole.
    ok(
        &ds,
        &["glyph", "set-pen-scale", "uni4343.left", "--scale", "1.1"],
    );
    let review = ok(&ds, &["font", "review"]);
    let off: std::collections::BTreeMap<String, Value> =
        coded(&review, "off_one_pen").into_iter().collect();
    let scaled = &off["uni4E00"];
    assert_eq!(scaled["severity"], "medium", "{scaled}");
    assert!(
        scaled["message"].as_str().unwrap().contains("darker grey"),
        "{scaled}"
    );
    assert!(
        scaled["fix"]
            .as_str()
            .unwrap()
            .starts_with("glyph set-pen-scale uni4E00 --scale 1"),
        "{scaled}"
    );
    let own_pen = &off["uni65E5"];
    assert_eq!(own_pen["severity"], "low", "{own_pen}");
    assert_eq!(own_pen["fix"], "glyph clear-pen uni65E5", "{own_pen}");
    let form = &off["uni4343.left"];
    assert_eq!(form["severity"], "medium", "{form}");
    // The most that a person set is not asked to rise.
    assert!(!off.contains_key("uni53E3"), "{off:?}");
    assert_eq!(off.len(), 3, "{off:?}");
    // No crowded character is sent to a plain pen scale, which this remark
    // would then report: under one pen the fix keeps the most.
    for (glyph, f) in coded(&review, "crowded_strokes") {
        let fix = f["fix"].as_str().unwrap();
        if fix.starts_with("glyph set-pen-scale") {
            assert!(fix.contains("--at-most"), "{glyph}: {fix}");
        }
    }

    // Each fix clears its remark.
    ok(&ds, &["glyph", "set-pen-scale", "uni4E00", "--scale", "1"]);
    ok(
        &ds,
        &["glyph", "set-pen-scale", "uni4343.left", "--scale", "1"],
    );
    ok(&ds, &["glyph", "clear-pen", "uni65E5"]);
    let fixed = ok(&ds, &["font", "review"]);
    assert!(
        coded(&fixed, "off_one_pen").is_empty(),
        "{:?}",
        coded(&fixed, "off_one_pen")
    );

    // A review kept from before the choice is not served after it: the
    // policy is in the review's stamp.
    ok(
        &ds,
        &["glyph", "set-pen-scale", "uni4E00", "--scale", "1.2"],
    );
    let kept = ok(&ds, &["font", "review"]);
    assert_eq!(coded(&kept, "off_one_pen").len(), 1);
    undo_latest(&ds);
    ok(&ds, &["font", "weight-policy", "even-colour"]);
    ok(
        &ds,
        &["glyph", "set-pen-scale", "uni4E00", "--scale", "1.2"],
    );
    assert!(coded(&ok(&ds, &["font", "review"]), "off_one_pen").is_empty());
}
