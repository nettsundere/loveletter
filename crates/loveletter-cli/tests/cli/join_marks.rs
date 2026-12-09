//! CLI blackbox test: the person marks joined pairs good or bad by eye
//! (`font join mark`), and the join measure learns from the marks (`font
//! join learn`). `font join check` then ranks every pair marked bad worse
//! than every pair marked good. A mark goes stale when a letter of its pair
//! is redrawn. A correction (a hand kern, a letter set apart, a joined form
//! redrawn by hand) also marks the pair that it corrected, in the name of
//! the session's actor. Undoing the correction withdraws the mark. Undoing
//! a change that joined a letter, or that drew a letter's forms again,
//! counts as a verdict on what the engine drew. An agent's marks are
//! counted and kept apart. Below the UI layer because the learned weights,
//! the agreement, every pair's features and the counts per actor are
//! numbers that the Join Check sheet does not show one by one.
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

fn run(font: Option<&Path>, args: &[&str]) -> (bool, Value) {
    let mut cmd = loveletter();
    if let Some(font) = font {
        cmd.arg("--font").arg(font);
    }
    let out = cmd.args(args).output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.success() && v["ok"] == true, v)
}

fn ok(font: Option<&Path>, args: &[&str]) -> Value {
    let (good, v) = run(font, args);
    assert!(good, "{args:?}: {v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str]) -> Value {
    let (good, v) = run(Some(font), args);
    assert!(!good, "{args:?} should fail: {v}");
    v["error"].clone()
}

fn joined_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "latin-cursive"],
        &[],
    )
}

/// Every pair that `font join check` scores, by (left, right).
fn pairs(font: &Path) -> Vec<Value> {
    ok(Some(font), &["font", "join", "check", "--no-legibility"])["pairs"]
        .as_array()
        .unwrap()
        .clone()
}

fn key(p: &Value) -> (String, String) {
    (
        p["left"].as_str().unwrap().to_owned(),
        p["right"].as_str().unwrap().to_owned(),
    )
}

fn score_of(pairs: &[Value], pair: &(String, String)) -> f64 {
    pairs.iter().find(|p| key(p) == *pair).unwrap()["score"]
        .as_f64()
        .unwrap()
}

/// Two letters of the basic Latin alphabet.
fn basic(p: &Value) -> bool {
    let one = |s: &str| s.len() == 1 && s.chars().all(|c| c.is_ascii_lowercase());
    one(p["left"].as_str().unwrap()) && one(p["right"].as_str().unwrap())
}

#[test]
fn marks_teach_the_join_measure_to_rank_what_the_eye_calls_bad_worst() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());

    // With no marks, the score is the measure's own: the plain sum of its
    // eight terms. The features that are read only for learning weigh nothing.
    let before = pairs(&ds);
    let own = [
        "angle",
        "offset",
        "curvature",
        "pen_width",
        "crossing",
        "crowding",
        "too_close",
        "too_far",
    ];
    for p in before.iter().filter(|p| p["broken"] == false) {
        let sum: f64 = own
            .iter()
            .map(|k| p["features"][k].as_f64().unwrap_or(0.0))
            .sum();
        assert!((sum - p["score"].as_f64().unwrap()).abs() < 2e-3, "{p}");
        assert!(p["marked"].is_null(), "{p}");
    }

    // The eye disagrees with the measure. The person calls bad some pairs
    // that the measure finds good: the ones that turn most through the join.
    // The person calls good some pairs that the measure finds poor: those
    // that turn least.
    let mut joined: Vec<&Value> = before
        .iter()
        .filter(|p| p["broken"] == false && basic(p))
        .collect();
    joined.sort_by(|a, b| {
        a["score"]
            .as_f64()
            .unwrap()
            .total_cmp(&b["score"].as_f64().unwrap())
    });
    let half = joined.len() / 2;
    let turn = |p: &&Value| p["features"]["turn"].as_f64().unwrap();
    let mut better: Vec<&Value> = joined[..half].to_vec();
    better.sort_by(|a, b| turn(b).total_cmp(&turn(a)));
    let mut worse: Vec<&Value> = joined[half..].to_vec();
    worse.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
    let bad: Vec<(String, String)> = better.iter().take(3).map(|p| key(p)).collect();
    let good: Vec<(String, String)> = worse.iter().take(3).map(|p| key(p)).collect();
    for (pairs, verdict) in [(&bad, "bad"), (&good, "good")] {
        for (l, r) in pairs.iter() {
            let reply = ok(
                Some(&ds),
                &["font", "join", "mark", l, r, verdict, "--note", "by eye"],
            );
            assert!(
                reply["marks"]["marks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|m| m["left"] == l.as_str()
                        && m["right"] == r.as_str()
                        && m["verdict"] == verdict
                        && m["note"] == "by eye"
                        && m["stale"] == false),
                "{reply}"
            );
        }
    }
    let marks = ok(Some(&ds), &["font", "join", "marks"]);
    assert_eq!(marks["good"], 3, "{marks}");
    assert_eq!(marks["bad"], 3, "{marks}");
    assert_eq!(marks["learned"], false, "{marks}");

    // Marking alone changes no score; the check shows each pair's mark.
    let marked = pairs(&ds);
    for p in &marked {
        assert_eq!(score_of(&before, &key(p)), p["score"].as_f64().unwrap());
    }
    assert!(
        marked
            .iter()
            .any(|p| key(p) == bad[0] && p["marked"] == "bad")
    );

    // Learning orders every bad mark above every good one.
    let learned = ok(Some(&ds), &["font", "join", "learn"]);
    assert!(
        learned["agreement_before"].as_f64().unwrap() < 1.0,
        "{learned}"
    );
    assert_eq!(learned["agreement_after"], 1.0, "{learned}");
    assert_eq!(learned["marks_used"], 6, "{learned}");
    assert!(
        !learned["weighs_most"].as_array().unwrap().is_empty(),
        "{learned}"
    );
    assert!(learned["probably_bad"].is_array(), "{learned}");
    let after = pairs(&ds);
    let least_bad = bad
        .iter()
        .map(|p| score_of(&after, p))
        .fold(f64::INFINITY, f64::min);
    let worst_good = good
        .iter()
        .map(|p| score_of(&after, p))
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(least_bad > worst_good, "{least_bad} vs {worst_good}");
    assert_eq!(ok(Some(&ds), &["font", "join", "marks"])["learned"], true);

    // Redrawing a letter of a marked pair makes its mark stale, and learning
    // then leaves the mark out. The redrawn letter is one of the first bad
    // pair's letters, chosen so that some other bad and good marks stay
    // fresh and learning can run.
    let touches = |l: &str, p: &(String, String)| p.0 == l || p.1 == l;
    let letter = [bad[0].1.clone(), bad[0].0.clone()]
        .into_iter()
        .find(|l| bad.iter().any(|p| !touches(l, p)) && good.iter().any(|p| !touches(l, p)))
        .expect("a letter of the first bad pair leaves other marks fresh");
    ok(
        Some(&ds),
        &["glyph", "add-stroke", &letter, "--id", "redrawn"],
    );
    let marks = ok(Some(&ds), &["font", "join", "marks"]);
    let stale: Vec<&Value> = marks["marks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["stale"] == true)
        .collect();
    assert!(!stale.is_empty(), "{marks}");
    assert!(
        stale
            .iter()
            .all(|m| m["left"] == letter.as_str() || m["right"] == letter.as_str()),
        "{marks}"
    );
    assert!(
        pairs(&ds)
            .iter()
            .any(|p| key(p) == bad[0] && p["mark_stale"] == true)
    );
    let relearned = ok(Some(&ds), &["--dry-run", "font", "join", "learn"]);
    assert_eq!(relearned["marks_stale"], stale.len(), "{relearned}");
    // Marking the pair again records a verdict on the drawing as it is now.
    ok(
        Some(&ds),
        &["font", "join", "mark", &bad[0].0, &bad[0].1, "bad"],
    );
    assert_eq!(
        ok(Some(&ds), &["font", "join", "marks"])["stale"],
        stale.len() - 1
    );

    // `--forget` goes back to the measure's own scores and keeps the marks.
    ok(Some(&ds), &["font", "join", "learn", "--forget"]);
    let forgot = ok(Some(&ds), &["font", "join", "marks"]);
    assert_eq!(forgot["learned"], false);
    assert_eq!(forgot["marks"].as_array().unwrap().len(), 6);
    let own_again = pairs(&ds);
    for p in own_again.iter().filter(|p| p["broken"] == false) {
        let sum: f64 = own
            .iter()
            .map(|k| p["features"][k].as_f64().unwrap_or(0.0))
            .sum();
        assert!((sum - p["score"].as_f64().unwrap()).abs() < 2e-3, "{p}");
    }

    // Clearing removes every mark in one undo step.
    let cleared = ok(Some(&ds), &["font", "join", "marks", "--clear"]);
    assert_eq!(cleared["marks"].as_array().unwrap().len(), 0, "{cleared}");
    let history = ok(Some(&ds), &["history"]);
    let id = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string();
    ok(Some(&ds), &["undo", "--id", &id]);
    assert_eq!(
        ok(Some(&ds), &["font", "join", "marks"])["marks"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
}

#[test]
fn join_marks_refuse_plainly() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    // A letter the font does not have.
    let e = fails(&ds, &["font", "join", "mark", "n", "nosuchletter", "bad"]);
    assert_eq!(e["code"], "not_found", "{e}");
    assert!(e["hint"].as_str().unwrap().contains("join check"), "{e}");
    // Clearing a mark that is not there.
    let e = fails(&ds, &["font", "join", "mark", "n", "i", "clear"]);
    assert_eq!(e["code"], "not_found", "{e}");
    // Learning with nothing to learn from.
    let e = fails(&ds, &["font", "join", "learn"]);
    assert_eq!(e["code"], "validation", "{e}");
    assert!(
        e["hint"].as_str().unwrap().contains("font join mark"),
        "{e}"
    );
    // A font whose letters stand apart has no join to mark.
    let plain = tempfile::tempdir().unwrap();
    ok(
        None,
        &[
            "font",
            "new",
            plain.path().to_str().unwrap(),
            "--family",
            "Plain",
            "--template",
            "latin-basic",
        ],
    );
    let e = fails(
        &plain.path().join("Plain.designspace"),
        &["font", "join", "mark", "n", "i", "good"],
    );
    assert!(e["hint"].as_str().unwrap().contains("font join on"), "{e}");
}

/// The format the font was saved with, from its lib.
fn format(dir: &Path) -> u64 {
    let lib = std::fs::read_to_string(dir.join("Demo-Regular.ufo").join("lib.plist")).unwrap();
    let key = "<key>com.loveletter.format</key>\n\t<integer>";
    let from = lib.find(key).expect("the format key") + key.len();
    let to = lib[from..].find("</integer>").unwrap() + from;
    lib[from..to].parse().unwrap()
}

/// An older build would drop the marks and the learned weights on save. A
/// build from before marks recorded who made them and what they judged
/// would drop that record too. So a font that holds a mark needs format 12
/// at least, which those builds refuse in plain words. A joined font is
/// saved at 16 already: it records the join engine that drew its forms,
/// which an older build would drop. So marking never lowers the format, and
/// taking the mark away keeps it, because the history still holds the mark.
/// Below the UI layer because the format is only in the saved files.
#[test]
fn a_font_with_join_marks_needs_the_newer_format() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    assert_eq!(
        format(dir.path()),
        crate::format_number::newest(),
        "a joined font records its engine"
    );
    ok(Some(&ds), &["font", "join", "mark", "n", "i", "good"]);
    assert_eq!(format(dir.path()), crate::format_number::newest());
    // Taking the mark away keeps the format: the history still holds it.
    ok(Some(&ds), &["font", "join", "mark", "n", "i", "clear"]);
    assert_eq!(format(dir.path()), crate::format_number::newest());
}

fn marks(font: &Path) -> Value {
    ok(Some(font), &["font", "join", "marks"])
}

/// The id of the latest applied change, as `history` lists it.
fn latest_id(font: &Path) -> String {
    ok(Some(font), &["history"])["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string()
}

fn undo_latest(font: &Path) {
    let id = latest_id(font);
    ok(Some(font), &["undo", "--id", &id]);
}

fn redo_next(font: &Path) {
    let id = ok(Some(font), &["history"])["entries"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|e| e["applied"] == false)
        .unwrap()["id"]
        .to_string();
    ok(Some(font), &["redo", "--id", &id]);
}

/// A pair of joined letters, by glyph names.
type Pair = (String, String);

/// Pairs where the eye disagrees with the measure, as the first test
/// picks them: three to call bad among the measure's better half, and three
/// to call good among its worse half.
fn eye_disagrees(before: &[Value]) -> (Vec<Pair>, Vec<Pair>) {
    let mut joined: Vec<&Value> = before
        .iter()
        .filter(|p| p["broken"] == false && basic(p))
        .collect();
    joined.sort_by(|a, b| {
        a["score"]
            .as_f64()
            .unwrap()
            .total_cmp(&b["score"].as_f64().unwrap())
    });
    let half = joined.len() / 2;
    let turn = |p: &&Value| p["features"]["turn"].as_f64().unwrap();
    let mut better: Vec<&Value> = joined[..half].to_vec();
    better.sort_by(|a, b| turn(b).total_cmp(&turn(a)));
    let mut worse: Vec<&Value> = joined[half..].to_vec();
    worse.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
    (
        better.iter().take(3).map(|p| key(p)).collect(),
        worse.iter().take(3).map(|p| key(p)).collect(),
    )
}

#[test]
fn a_correction_marks_the_pair_it_judged_and_undo_withdraws_the_mark() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let before = pairs(&ds);
    let (l, r) = key(before
        .iter()
        .find(|p| p["broken"] == false && basic(p))
        .expect("a joined pair of basic letters"));

    // Kerning a joined pair by hand shows that the pair looked wrong as it
    // stood. It records a bad mark by the session's actor, from that
    // correction, with the features that the measure read off the pair then.
    ok(Some(&ds), &["kern", "set", &l, &r, "-40"]);
    let m = marks(&ds);
    assert_eq!(m["implied"], 1, "{m}");
    assert_eq!(m["by_hand"], 0, "{m}");
    assert_eq!(m["bad"], 1, "{m}");
    assert_eq!(m["kept_apart"], 0, "{m}");
    let mark = &m["marks"][0];
    assert_eq!(mark["left"], l.as_str(), "{m}");
    assert_eq!(mark["right"], r.as_str(), "{m}");
    assert_eq!(mark["verdict"], "bad", "{m}");
    assert_eq!(mark["actor"], "cli", "{m}");
    assert_eq!(mark["implied_by"], format!("kern {l} {r} = -40"), "{m}");
    assert_eq!(mark["teaches"], true, "{m}");
    assert_eq!(mark["stale"], false, "{m}");
    let by_actor = m["by_actor"].as_array().unwrap();
    assert_eq!(by_actor.len(), 1, "{m}");
    assert_eq!(by_actor[0]["actor"], "cli", "{m}");
    assert_eq!(by_actor[0]["implied"], 1, "{m}");
    assert_eq!(by_actor[0]["teaches"], true, "{m}");
    // `font join check` shows the mark on the pair and whose mark it is.
    let checked = pairs(&ds);
    let p = checked
        .iter()
        .find(|p| key(p) == (l.clone(), r.clone()))
        .unwrap();
    assert_eq!(p["marked"], "bad", "{p}");
    assert_eq!(p["marked_by"], "cli", "{p}");
    assert_eq!(p["mark_implied_by"], format!("kern {l} {r} = -40"), "{p}");
    assert!(p["mark_stale"].is_null(), "{p}");
    // A marked pair stays listed past `--top`, however well it scores:
    // the cut is for the pairs that nobody judged.
    let top = ok(
        Some(&ds),
        &["font", "join", "check", "--top", "0", "--no-legibility"],
    );
    let listed = top["pairs"].as_array().unwrap();
    assert_eq!(listed.len(), 1, "{top}");
    assert_eq!(key(&listed[0]), (l.clone(), r.clone()), "{top}");
    // The mark is part of the kern's own change: undo withdraws it, and redo
    // records it again.
    undo_latest(&ds);
    assert_eq!(marks(&ds)["marks"].as_array().unwrap().len(), 0);
    redo_next(&ds);
    assert_eq!(marks(&ds)["implied"], 1);
    undo_latest(&ds);

    // Joining a capital records no verdict: there was no pair to see (the
    // template's capitals already join by shape, so nothing moves).
    ok(Some(&ds), &["glyph", "join", "T", "on"]);
    assert_eq!(marks(&ds)["marks"].as_array().unwrap().len(), 0);
    let led = pairs(&ds)
        .iter()
        .filter(|p| p["left"] == "T" && p["broken"] == false)
        .count();
    assert!(led > 0, "T leads joined pairs once joined");
    // Setting it apart records a verdict on every pair that it led, as each
    // pair stood.
    ok(Some(&ds), &["glyph", "join", "T", "off"]);
    let m = marks(&ds);
    assert_eq!(m["implied"], led, "{m}");
    assert!(
        m["marks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["left"] == "T"
                && x["verdict"] == "bad"
                && x["implied_by"] == "set apart T"
                && x["actor"] == "cli"
                && x["stale"] == false),
        "{m}"
    );
    // Undoing the correction withdraws its marks; redoing it records them.
    undo_latest(&ds);
    assert_eq!(marks(&ds)["marks"].as_array().unwrap().len(), 0);
    redo_next(&ds);
    assert_eq!(marks(&ds)["implied"], led);
    // Undoing a change that joined a letter takes its joins away too. That
    // counts as a verdict on them, held by that change, so Redo withdraws it
    // and Undo repeats it. (The marks that the correction left are cleared
    // first, so only the marks from the undo are counted.)
    ok(Some(&ds), &["font", "join", "marks", "--clear"]);
    ok(Some(&ds), &["glyph", "join", "T", "on"]);
    assert_eq!(marks(&ds)["marks"].as_array().unwrap().len(), 0);
    undo_latest(&ds);
    let m = marks(&ds);
    assert_eq!(m["implied"], led, "{m}");
    assert!(
        m["marks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["left"] == "T"
                && x["verdict"] == "bad"
                && x["implied_by"] == "undo join T"
                && x["actor"] == "cli"),
        "{m}"
    );
    redo_next(&ds);
    assert_eq!(marks(&ds)["marks"].as_array().unwrap().len(), 0);
    undo_latest(&ds);
    assert_eq!(marks(&ds)["implied"], led);
    redo_next(&ds);
    assert_eq!(marks(&ds)["marks"].as_array().unwrap().len(), 0);

    // Not a verdict on any pair: a redraw of a letter, its spacing, and
    // a joined letter joined again.
    ok(Some(&ds), &["glyph", "add-stroke", &l, "--id", "redrawn"]);
    ok(Some(&ds), &["glyph", "set-advance", &r, "--advance", "600"]);
    ok(Some(&ds), &["glyph", "join", "T", "on"]);
    ok(Some(&ds), &["glyph", "join", "T", "auto"]);
    assert_eq!(marks(&ds)["marks"].as_array().unwrap().len(), 0);
}

#[test]
fn learn_counts_marks_by_kind_and_actor_and_keeps_an_agents_apart() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = joined_font(twin_dir.path());
    let before = pairs(&ds);
    let (bad, good) = eye_disagrees(&before);
    // The person marks by hand, and corrects one more pair by hand.
    for font in [&ds, &twin] {
        for (pairs, verdict) in [(&bad, "bad"), (&good, "good")] {
            for (l, r) in pairs {
                ok(Some(font), &["font", "join", "mark", l, r, verdict]);
            }
        }
    }
    let kerned = key(before
        .iter()
        .find(|p| {
            p["broken"] == false && basic(p) && !bad.contains(&key(p)) && !good.contains(&key(p))
        })
        .unwrap());
    for font in [&ds, &twin] {
        ok(Some(font), &["kern", "set", &kerned.0, &kerned.1, "-30"]);
    }
    // An agent marks pairs of its own, under its name. Its marks are
    // counted, shown and kept apart. It cannot replace the person's mark.
    let agents: Vec<(String, String)> = before
        .iter()
        .filter(|p| {
            p["broken"] == false
                && basic(p)
                && !bad.contains(&key(p))
                && !good.contains(&key(p))
                && key(p) != kerned
        })
        .take(2)
        .map(key)
        .collect();
    for ((l, r), verdict) in agents.iter().zip(["bad", "good"]) {
        ok(
            Some(&ds),
            &["--actor", "claude", "font", "join", "mark", l, r, verdict],
        );
    }
    let e = fails(
        &ds,
        &[
            "--actor", "claude", "font", "join", "mark", &good[0].0, &good[0].1, "bad",
        ],
    );
    assert_eq!(e["code"], "validation", "{e}");
    assert!(
        e["message"].as_str().unwrap().contains("cannot replace"),
        "{e}"
    );
    let m = marks(&ds);
    assert_eq!(m["by_hand"], 8, "{m}");
    assert_eq!(m["implied"], 1, "{m}");
    assert_eq!(m["kept_apart"], 2, "{m}");
    assert_eq!(m["good"], 3, "{m}");
    assert_eq!(m["bad"], 4, "{m}");
    let agent = m["by_actor"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["actor"] == "claude")
        .unwrap();
    assert_eq!(agent["by_hand"], 2, "{m}");
    assert_eq!(agent["teaches"], false, "{m}");
    assert!(
        m["marks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["actor"] == "claude")
            .all(|x| x["teaches"] == false),
        "{m}"
    );

    // Learning reports how many marks of each kind it read and from whom.
    // The agent's marks move nothing: the twin without them learns the same
    // weights. And when the agent itself runs learning, its own marks still
    // teach nothing.
    let learned = ok(Some(&ds), &["font", "join", "learn"]);
    assert_eq!(learned["marks_used"], 7, "{learned}");
    assert_eq!(learned["by_hand"], 6, "{learned}");
    assert_eq!(learned["implied"], 1, "{learned}");
    assert_eq!(learned["marks_kept_apart"], 2, "{learned}");
    let cli = learned["by_actor"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["actor"] == "cli")
        .unwrap();
    assert_eq!(cli["by_hand"], 6, "{learned}");
    assert_eq!(cli["implied"], 1, "{learned}");
    assert_eq!(cli["teaches"], true, "{learned}");
    let twin_learned = ok(Some(&twin), &["font", "join", "learn"]);
    assert_eq!(learned["weights"], twin_learned["weights"]);
    let as_agent = ok(
        Some(&ds),
        &["--dry-run", "--actor", "claude", "font", "join", "learn"],
    );
    assert_eq!(as_agent["weights"], learned["weights"]);
    assert_eq!(as_agent["marks_kept_apart"], 2, "{as_agent}");
    // An agent clearing the marks clears only its own.
    let cleared = ok(
        Some(&ds),
        &["--actor", "claude", "font", "join", "marks", "--clear"],
    );
    assert_eq!(cleared["kept_apart"], 0, "{cleared}");
    assert_eq!(cleared["by_hand"], 6, "{cleared}");
    assert_eq!(cleared["implied"], 1, "{cleared}");
}

/// The strokes of `form` with its exit's last point moved to `to`: a hand
/// redraw of a joined form.
fn redrawn(font: &Path, form: &str, to: &str) -> String {
    let shown = ok(Some(font), &["glyph", "show", form]);
    let mut strokes = shown["glyph"]["strokes"].clone();
    for stroke in strokes.as_array_mut().unwrap() {
        if stroke["id"] == "join-out" {
            let path = stroke["skeleton"].as_str().unwrap();
            let cut = path.rfind(' ').unwrap();
            stroke["skeleton"] = Value::from(format!("{} {to}", &path[..cut]));
        }
    }
    strokes.to_string()
}

#[test]
fn redrawing_a_joined_form_by_hand_marks_its_pairs_and_undoing_the_engines_redraw_judges_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let led = pairs(&ds)
        .iter()
        .filter(|p| p["left"] == "T" && p["broken"] == false)
        .count();
    assert!(led > 0, "T leads joined pairs");
    // The person redraws T's joined form by hand. Every pair that it leads
    // came out differently, so the correction marks each one bad as it stood.
    let strokes = redrawn(&ds, "T.join_out", "470,90");
    ok(
        Some(&ds),
        &["glyph", "set-skeleton", "T.join_out", "--strokes", &strokes],
    );
    let m = marks(&ds);
    assert_eq!(m["implied"], led, "{m}");
    let all = |m: &Value, implied_by: &str| {
        m["marks"].as_array().unwrap().iter().all(|x| {
            x["left"] == "T"
                && x["verdict"] == "bad"
                && x["implied_by"] == implied_by
                && x["actor"] == "cli"
                && x["teaches"] == true
        })
    };
    assert!(all(&m, "edit strokes of T.join_out"), "{m}");
    // Undoing one's own redraw withdraws its marks and records no verdict:
    // the font is as it was. Redo puts the verdict back.
    undo_latest(&ds);
    assert_eq!(marks(&ds)["marks"].as_array().unwrap().len(), 0);
    redo_next(&ds);
    assert!(all(&marks(&ds), "edit strokes of T.join_out"));

    // Drawing a letter's forms again is a run of the engine, not a verdict.
    // Undoing that run is a verdict.
    ok(Some(&ds), &["font", "join", "marks", "--clear"]);
    ok(
        Some(&ds),
        &["font", "join", "on", "--glyph", "T", "--redraw"],
    );
    assert_eq!(marks(&ds)["marks"].as_array().unwrap().len(), 0);
    undo_latest(&ds);
    let m = marks(&ds);
    assert_eq!(m["implied"], led, "{m}");
    assert!(all(&m, "undo redraw T joined forms"), "{m}");

    // An agent's redraw of a form marks the pairs under the agent's name,
    // kept apart.
    let fresh_dir = tempfile::tempdir().unwrap();
    let fresh = joined_font(fresh_dir.path());
    let strokes = redrawn(&fresh, "T.join_out", "470,90");
    ok(
        Some(&fresh),
        &[
            "--actor",
            "claude",
            "glyph",
            "set-skeleton",
            "T.join_out",
            "--strokes",
            &strokes,
        ],
    );
    let m = marks(&fresh);
    assert_eq!(m["kept_apart"], led, "{m}");
    assert_eq!(m["bad"], 0, "an agent's marks teach nothing: {m}");
}
