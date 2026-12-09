//! CLI blackbox test: every pair kerned by hand counts as a mark, with no
//! thumb button to press. The mark records who kerned the pair (the
//! session's actor) and what text showed for it before. `kern marks` lists
//! these marks. Only the person's own marks teach the voice. A hand
//! correction moves the learned voice exactly as the person's explicit
//! good mark on the same kern does. An agent's correction moves nothing
//! until the person marks it good. Below the UI layer because the Kerning
//! Voice sheet sums up the voice's five numbers, the actors and the font
//! format in one line, not one by one.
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
    (out.status.success() && v["ok"] == true, v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (good, v) = run(font, args);
    assert!(good, "{args:?}: {v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str]) -> Value {
    let (good, v) = run(font, args);
    assert!(!good, "{args:?} should fail: {v}");
    v["error"].clone()
}

/// A Latin font with its glyphs drawn, unkerned.
fn font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The voice that `kern auto` would kern in, and where it comes from.
fn voice(font: &Path) -> (Value, String) {
    let v = ok(font, &["kern", "voice", "show"]);
    let numbers = [
        "capitals",
        "capital_lower",
        "lowercase",
        "lower_capital",
        "punctuation",
    ]
    .map(|k| v[k].clone());
    (
        Value::Array(numbers.to_vec()),
        v["source"].as_str().unwrap().to_owned(),
    )
}

/// The id of the latest applied change, as `history` lists it.
fn latest_id(font: &Path) -> String {
    ok(font, &["history"])["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string()
}

/// The format that the font was saved with, from its lib.
fn format(dir: &Path) -> u64 {
    let lib = std::fs::read_to_string(dir.join("Demo-Regular.ufo/lib.plist")).unwrap();
    let at = lib.find("com.loveletter.format").unwrap();
    let rest = &lib[at..];
    let start = rest.find("<integer>").unwrap() + "<integer>".len();
    let end = rest.find("</integer>").unwrap();
    rest[start..end].parse().unwrap()
}

#[test]
fn a_hand_kern_teaches_the_voice_as_a_good_mark_does_and_an_agents_waits_for_the_person() {
    let (person_dir, agent_dir, plain_dir) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let (person, agent, plain) = (
        font(person_dir.path()),
        font(agent_dir.path()),
        font(plain_dir.path()),
    );
    let (untaught, source) = voice(&plain);
    assert_eq!(source, "plain");

    // The person corrects T·o by hand. The correction is a mark of its own,
    // under the person's name, with the text that showed before. The voice
    // learns from it with no thumb button pressed.
    let was = ok(&person, &["kern", "get", "T", "o"])["effective"].clone();
    ok(&person, &["kern", "set", "T", "o", "-120"]);
    let got = ok(&person, &["kern", "get", "T", "o"]);
    assert_eq!(got["kerned_by"], "cli", "{got}");
    assert_eq!(got["teaches"], true, "{got}");
    let marks = ok(&person, &["kern", "marks"]);
    assert_eq!(marks["teaching"], 1, "{marks}");
    assert_eq!(marks["kept_apart"], 0, "{marks}");
    let mark = &marks["marks"][0];
    assert_eq!(
        (&mark["left"], &mark["right"], &mark["actor"]),
        (&Value::from("T"), &Value::from("o"), &Value::from("cli")),
        "{marks}"
    );
    assert_eq!(mark["value"], -120.0, "{marks}");
    assert_eq!(mark["was"], was, "{marks}");
    let (taught, source) = voice(&person);
    assert_eq!(source, "fitted", "{taught}");
    assert_ne!(taught, untaught, "a hand pair moves the voice");

    // An agent makes the same correction. The pair is kept by hand, under
    // the agent's name, and the voice does not learn from it.
    ok(
        &agent,
        &["--actor", "claude", "kern", "set", "T", "o", "-120"],
    );
    let got = ok(&agent, &["kern", "get", "T", "o"]);
    assert_eq!(got["by_hand"], true, "{got}");
    assert_eq!(got["kerned_by"], "claude", "{got}");
    assert_eq!(got["teaches"], false, "{got}");
    assert_eq!(voice(&agent), (untaught.clone(), "plain".to_owned()));
    let marks = ok(&agent, &["kern", "marks"]);
    assert_eq!(marks["kept_apart"], 1, "{marks}");
    assert_eq!(marks["by_actor"][0]["actor"], "claude", "{marks}");
    assert_eq!(marks["by_actor"][0]["teaching"], 0, "{marks}");
    assert!(
        marks["next"].as_str().unwrap().contains("kern mark"),
        "{marks}"
    );
    // The agent cannot make its own pair teach the voice, one by one or all
    // at once. The refusal names what the person can do.
    for args in [
        &["--actor", "claude", "kern", "mark", "T", "o", "good"][..],
        &["--actor", "claude", "kern", "marks", "--teach"][..],
    ] {
        let e = fails(&agent, args);
        assert_eq!(e["code"], "validation", "{e}");
        assert!(e["hint"].as_str().unwrap().contains("person"), "{e}");
    }

    // The person marks the agent's pair good. The explicit mark teaches the
    // voice exactly as the person's own correction did.
    let marked = ok(&agent, &["kern", "mark", "T", "o", "good"]);
    assert_eq!(marked["changed"], true, "{marked}");
    assert_eq!(marked["mark"]["taught_by"], "cli", "{marked}");
    assert_eq!(marked["mark"]["teaches"], true, "{marked}");
    assert_eq!(voice(&agent), (taught.clone(), "fitted".to_owned()));
    // Marking it again changes nothing. Clear removes the mark, and so does
    // undoing the mark.
    let again = ok(&agent, &["kern", "mark", "T", "o", "good"]);
    assert_eq!(again["changed"], false, "{again}");
    ok(&agent, &["kern", "mark", "T", "o", "clear"]);
    assert_eq!(voice(&agent), (untaught.clone(), "plain".to_owned()));
    ok(&agent, &["undo", "--id", &latest_id(&agent)]);
    assert_eq!(voice(&agent), (taught.clone(), "fitted".to_owned()));
    ok(&agent, &["undo", "--id", &latest_id(&agent)]);
    assert_eq!(voice(&agent), (untaught.clone(), "plain".to_owned()));
    // --teach marks every agent's pair good in one undo step.
    let teach = ok(&agent, &["kern", "marks", "--teach"]);
    assert_eq!(teach["taught"], 1, "{teach}");
    assert_eq!(teach["kept_apart"], 0, "{teach}");
    assert_eq!(voice(&agent), (taught.clone(), "fitted".to_owned()));
    let nothing = ok(&agent, &["kern", "marks", "--teach"]);
    assert_eq!(nothing["taught"], 0, "{nothing}");

    // The person's good mark on a pair that nobody kerned keeps the pair at
    // its kern, by hand, under the person's name. A clear with no good mark
    // to remove is refused, and the refusal says what to do instead.
    let marked = ok(&plain, &["kern", "mark", "A", "V", "good"]);
    assert_eq!(marked["mark"]["actor"], "cli", "{marked}");
    assert_eq!(
        ok(&plain, &["kern", "get", "A", "V"])["by_hand"],
        true,
        "a good mark keeps the pair by hand"
    );
    let e = fails(&plain, &["kern", "mark", "A", "V", "clear"]);
    assert_eq!(e["code"], "not_found", "{e}");
    assert!(e["hint"].as_str().unwrap().contains("kern delete"), "{e}");

    // Undoing the correction removes its mark together with the kern.
    // Returning the pair to the measured value removes the mark in the same
    // change.
    ok(&person, &["undo", "--id", &latest_id(&person)]);
    let marks = ok(&person, &["kern", "marks"]);
    assert_eq!(marks["marks"].as_array().unwrap().len(), 0, "{marks}");
    assert_eq!(voice(&person), (untaught.clone(), "plain".to_owned()));
    ok(&person, &["kern", "set", "T", "o", "-90"]);
    ok(&person, &["kern", "delete", "T", "o"]);
    let marks = ok(&person, &["kern", "marks"]);
    assert_eq!(marks["marks"].as_array().unwrap().len(), 0, "{marks}");
}

/// An older build would drop who kerned each pair on save. It also could
/// not read the op that records the kerner in the history. So a font with a
/// hand pair that records its kerner needs format 18, and older builds
/// refuse that format in plain words. Below the UI layer because the format
/// is only in the saved files.
#[test]
fn a_font_whose_hand_pairs_carry_their_maker_needs_the_newer_format() {
    let dir = tempfile::tempdir().unwrap();
    let ds = font(dir.path());
    ok(&ds, &["kern", "set", "T", "o", "-120"]);
    assert_eq!(format(dir.path()), crate::format_number::newest());
}

/// Undoing a `kern auto` is a vote against its values. Like a hand pair,
/// the vote records who cast it. An agent's undo leaves the table as it was
/// and teaches nothing. The person's undo of the same change is the vote
/// that `kern voice fit` reads.
#[test]
fn only_the_persons_undo_of_a_kern_auto_is_a_vote() {
    let dir = tempfile::tempdir().unwrap();
    let ds = font(dir.path());
    let undo_as = |actor: &str| {
        let id = latest_id(&ds);
        ok(&ds, &["--actor", actor, "undo", "--id", &id])
    };

    // A hand pair for the fit to start from.
    ok(&ds, &["kern", "set", "T", "o", "-90"]);
    // The agent kerns A·Y and takes it back: no vote.
    ok(&ds, &["--actor", "claude", "kern", "auto", "--pairs", "AY"]);
    assert!(
        ok(&ds, &["kern", "get", "A", "Y"])["effective"]
            .as_f64()
            .unwrap()
            < 0.0
    );
    let undone = undo_as("claude");
    assert!(undone["kern_votes"].is_null(), "{undone}");
    let shown = ok(&ds, &["kern", "voice", "show"]);
    assert_eq!(shown["votes"].as_array().unwrap().len(), 0, "{shown}");
    let fit = ok(&ds, &["--dry-run", "kern", "voice", "fit"]);
    assert_eq!(fit["votes"], 0, "{fit}");

    // Redone and undone by the person, the same change is one vote.
    ok(
        &ds,
        &["redo", "--id", &{
            let history = ok(&ds, &["history"]);
            history["entries"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["applied"] == false)
                .unwrap()["id"]
                .to_string()
        }],
    );
    let undone = undo_as("cli");
    assert_eq!(undone["kern_votes"], 1, "{undone}");
    let shown = ok(&ds, &["kern", "voice", "show"]);
    assert_eq!(shown["votes"][0]["left"], "A", "{shown}");
    let fit = ok(&ds, &["--dry-run", "kern", "voice", "fit"]);
    assert_eq!(fit["votes"], 1, "{fit}");
}
