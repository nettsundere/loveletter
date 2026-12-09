//! CLI blackbox tests: `history` says when each change was made, as a date
//! and time with its offset from UTC beside the count of seconds, and
//! `--since` and `--until` list the changes of a stretch of time. A reader
//! who wants the changes made after a date no longer calculates.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use assert_cmd::Command;
use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde_json::{Value, json};

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

/// Run the command in the time zone `zone` (the variable `TZ`), or in the
/// machine's own when `zone` is `None`.
fn run_in(zone: Option<&str>, font: &Path, args: &[&str]) -> (Value, Option<i32>) {
    let mut cmd = loveletter();
    if let Some(zone) = zone {
        cmd.env("TZ", zone);
    }
    let out = cmd.arg("--font").arg(font).args(args).output().unwrap();
    let reply = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (reply, out.status.code())
}

fn ok_in(zone: Option<&str>, font: &Path, args: &[&str]) -> Value {
    let (v, _) = run_in(zone, font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn ok(font: &Path, args: &[&str]) -> Value {
    ok_in(None, font, args)
}

/// The text of a `when`, read back as an instant with its offset.
fn instant(when: &Value) -> DateTime<FixedOffset> {
    let text = when.as_str().unwrap_or_else(|| panic!("a text: {when}"));
    DateTime::parse_from_rfc3339(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

/// The ids of the entries that `history` lists with `args`, newest first,
/// and how many changes the dates left.
fn listed(font: &Path, args: &[&str]) -> (Vec<u64>, u64) {
    let mut all = vec!["history"];
    all.extend(args);
    let reply = ok(font, &all);
    let ids = reply["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_u64().unwrap())
        .collect();
    (ids, reply["in_range"].as_u64().unwrap())
}

/// A font with three changes, each made in a second of its own, and the
/// three entries, oldest first.
fn three_changes(dir: &Path) -> (std::path::PathBuf, Vec<Value>) {
    let font = crate::fixtures::font_into(dir, &["--family", "Demo"], &[]);
    for (i, advance) in ["700", "710", "720"].into_iter().enumerate() {
        if i > 0 {
            // The history counts whole seconds, so a cut between two
            // changes needs them in different seconds.
            std::thread::sleep(std::time::Duration::from_millis(1100));
        }
        ok(&font, &["glyph", "set-advance", "A", "--advance", advance]);
    }
    let mut entries = ok(&font, &["history"])["entries"]
        .as_array()
        .unwrap()
        .clone();
    entries.reverse();
    assert_eq!(entries.len(), 3);
    (font, entries)
}

#[test]
fn every_time_of_a_change_is_also_a_date_with_its_offset() {
    let dir = tempfile::tempdir().unwrap();
    let font = crate::fixtures::font_into(dir.path(), &["--family", "Demo"], &[]);
    let before = Utc::now().timestamp();
    ok(&font, &["glyph", "set-advance", "A", "--advance", "700"]);
    ok(
        &font,
        &["note", "add", "--glyph", "A", "--text", "too wide"],
    );
    let after = Utc::now().timestamp();

    // The list: the text names the instant that the number counts.
    let history = ok(&font, &["history"]);
    assert_eq!(history["in_range"], 2, "{history}");
    for entry in history["entries"].as_array().unwrap() {
        let at = entry["at"].as_i64().unwrap();
        assert!((before..=after).contains(&at), "{entry}");
        assert_eq!(instant(&entry["when"]).timestamp(), at, "{entry}");
        // To the second, with an offset in hours and minutes.
        let text = entry["when"].as_str().unwrap();
        assert_eq!(text.len(), "2026-11-14T18:21:26+03:00".len(), "{text}");
    }

    // One change: the same field, the same text.
    let one = ok(&font, &["history", "--id", "1"]);
    assert_eq!(one["entry"]["at"], history["entries"][1]["at"]);
    assert_eq!(one["entry"]["when"], history["entries"][1]["when"]);

    // A note: `when` reads `created`, in every reply that shows the note.
    let notes = ok(&font, &["note", "list"]);
    let note = &notes["notes"][0];
    let created = note["created"].as_i64().unwrap();
    assert!((before..=after).contains(&created), "{note}");
    assert_eq!(instant(&note["when"]).timestamp(), created, "{note}");
    assert_eq!(&ok(&font, &["note", "show", "1"])["note"], note);
    let resolved = ok(&font, &["note", "resolve", "1", "--by", "1"]);
    assert_eq!(resolved["note"]["when"], note["when"], "{resolved}");
}

#[test]
fn since_and_until_list_the_changes_of_a_stretch_of_time() {
    let dir = tempfile::tempdir().unwrap();
    let (font, entries) = three_changes(dir.path());
    let when = |i: usize| entries[i]["when"].as_str().unwrap().to_owned();
    let (first, second, third) = (when(0), when(1), when(2));

    // By the exact instant of the middle change, which both flags include.
    assert_eq!(listed(&font, &["--since", &second]), (vec![3, 2], 2));
    assert_eq!(listed(&font, &["--until", &second]), (vec![2, 1], 2));
    assert_eq!(
        listed(&font, &["--since", &second, "--until", &second]),
        (vec![2], 1)
    );
    assert_eq!(listed(&font, &["--since", &third]), (vec![3], 1));
    assert_eq!(listed(&font, &["--until", &first]), (vec![1], 1));

    // The same instant with another offset, and as a commit writes it.
    let utc = instant(&entries[1]["when"]).with_timezone(&Utc);
    let zulu = utc.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    assert_eq!(listed(&font, &["--since", &zulu]), (vec![3, 2], 2));
    let east = utc.with_timezone(&FixedOffset::east_opt(5 * 3600 + 1800).unwrap());
    let as_a_commit = east.format("%Y-%m-%d %H:%M:%S %z").to_string();
    assert_eq!(listed(&font, &["--until", &as_a_commit]), (vec![2, 1], 2));

    // The dates cut first, and --limit keeps the newest of what they left:
    // `in_range` says how many that was.
    assert_eq!(
        listed(&font, &["--since", &second, "--limit", "1"]),
        (vec![3], 2)
    );
    assert_eq!(
        listed(&font, &["--until", &second, "--limit", "1"]),
        (vec![2], 2)
    );
    // Without a date, `in_range` counts every change.
    assert_eq!(listed(&font, &["--limit", "1"]), (vec![3], 3));

    // A date is its whole day on this machine's clock. The days are read
    // from the entries themselves, so the test holds across midnight.
    let day = |i: usize, shift: i64| {
        (instant(&entries[i]["when"]).date_naive() + Duration::days(shift)).to_string()
    };
    assert_eq!(listed(&font, &["--since", &day(0, 0)]), (vec![3, 2, 1], 3));
    assert_eq!(listed(&font, &["--until", &day(2, 0)]), (vec![3, 2, 1], 3));
    assert_eq!(listed(&font, &["--since", &day(0, -1)]), (vec![3, 2, 1], 3));
    assert_eq!(listed(&font, &["--until", &day(0, -1)]), (vec![], 0));
    assert_eq!(listed(&font, &["--since", &day(2, 1)]), (vec![], 0));
    assert_eq!(listed(&font, &["--until", &day(2, 1)]), (vec![3, 2, 1], 3));

    // A time without seconds is its whole minute: the list until the first
    // change's minute holds the first change.
    let minute = first[..16].to_owned();
    let (until_minute, _) = listed(&font, &["--until", &minute]);
    assert!(until_minute.contains(&1), "{minute}: {until_minute:?}");
    let (since_minute, _) = listed(&font, &["--since", &minute]);
    assert_eq!(since_minute, vec![3, 2, 1], "{minute}");

    // The reply shows how each date was read: a day from its first second
    // to its last.
    let reply = ok(
        &font,
        &["history", "--since", &day(0, 0), "--until", &day(0, 0)],
    );
    let since = reply["since"].as_str().unwrap();
    let until = reply["until"].as_str().unwrap();
    assert_eq!(&since[..19], format!("{}T00:00:00", day(0, 0)), "{reply}");
    assert_eq!(&until[..19], format!("{}T23:59:59", day(0, 0)), "{reply}");
    assert!(ok(&font, &["history"]).get("since").is_none());
}

#[test]
fn a_date_that_is_not_understood_is_refused_with_the_forms_to_give() {
    let dir = tempfile::tempdir().unwrap();
    let font = crate::fixtures::font_into(dir.path(), &["--family", "Demo"], &[]);
    for (flag, value) in [
        ("--since", "yesterday"),
        ("--until", "14.11.2026"),
        ("--since", "2026-13-01"),
        ("--since", "2026-02-30"),
        ("--until", "2026-11-14T25:00"),
        ("--since", "2026-11-14T18"),
        ("--since", "2026-11-14T18:48+3"),
        ("--until", "2026-11-14T18:48:05+25:00"),
        ("--since", "2026-11-14T"),
        ("--since", ""),
    ] {
        let (reply, code) = run_in(None, &font, &["history", flag, value]);
        assert_eq!(reply["ok"], false, "{flag} {value}: {reply}");
        assert_eq!(code, Some(2), "{flag} {value}");
        let error = &reply["error"];
        assert_eq!(error["code"], "usage", "{reply}");
        assert_eq!(
            error["message"],
            format!("loveletter does not read `{value}` as a date for {flag}"),
        );
        assert_eq!(error["details"]["value"], value);
        let hint = error["hint"].as_str().unwrap();
        for form in [
            "2026-11-14",
            "2026-11-14T18:48",
            "2026-11-14T18:48:05+03:00",
        ] {
            assert!(hint.contains(form), "{hint}");
        }
    }
    // The flags cut a list, so they do not go with one change or a packing.
    for other in [&["--id", "1"][..], &["--compact"]] {
        let mut args = vec!["history", "--since", "2026-11-14"];
        args.extend(other);
        let (reply, code) = run_in(None, &font, &args);
        assert_eq!(reply["error"]["code"], "usage", "{reply}");
        assert_eq!(code, Some(2));
    }
    // A refused date changed nothing and listed nothing.
    assert_eq!(ok(&font, &["history"])["entries"], json!([]));
}

/// The text is in the time zone of the machine that answers. On Unix that
/// zone is the variable `TZ` when it is set, so the same font is read here
/// in two zones. The zones are written as rules (`JST-9`), which need no
/// zone files, so the test also runs in a container without them. Windows
/// takes the zone from the system's setting and does not read `TZ`; there
/// the tests above run in the system's zone, and this one does not run.
#[cfg(unix)]
#[test]
fn two_time_zones_show_one_instant_with_two_offsets() {
    let dir = tempfile::tempdir().unwrap();
    let font = crate::fixtures::font_into(dir.path(), &["--family", "Demo"], &[]);
    ok(&font, &["glyph", "set-advance", "A", "--advance", "700"]);

    let tokyo = ok_in(Some("JST-9"), &font, &["history"])["entries"][0].clone();
    let new_york = ok_in(Some("EST5"), &font, &["history"])["entries"][0].clone();
    assert_eq!(tokyo["at"], new_york["at"]);
    let (east, west) = (instant(&tokyo["when"]), instant(&new_york["when"]));
    assert_eq!(east, west, "one instant");
    assert_eq!(east.timestamp(), tokyo["at"].as_i64().unwrap());
    assert_eq!(east.offset().local_minus_utc(), 9 * 3600, "{tokyo}");
    assert_eq!(west.offset().local_minus_utc(), -5 * 3600, "{new_york}");
    assert_ne!(tokyo["when"], new_york["when"]);

    // A date without an offset is a day of the zone that answers: the same
    // text names instants fourteen hours apart.
    let day = |zone: &str| {
        let reply = ok_in(Some(zone), &font, &["history", "--since", "2026-11-14"]);
        instant(&reply["since"])
    };
    assert_eq!(day("JST-9").to_rfc3339(), "2026-11-14T00:00:00+09:00");
    assert_eq!(day("EST5").to_rfc3339(), "2026-11-14T00:00:00-05:00");
    assert_eq!((day("EST5") - day("JST-9")).num_hours(), 14);
    // With an offset, the text names one instant in every zone.
    let exact = |zone: &str| {
        let args = ["history", "--until", "2026-11-14T18:48:05+03:00"];
        instant(&ok_in(Some(zone), &font, &args)["until"])
    };
    assert_eq!(exact("JST-9"), exact("EST5"));
    assert_eq!(exact("JST-9").to_rfc3339(), "2026-11-15T00:48:05+09:00");
}

/// Where the clock is set back an hour, it shows a time twice, and where it
/// is set forward, it never shows an hour. `--since` takes the first of two
/// and `--until` the last, and a time that the clock never showed cuts the
/// list at the jump.
#[cfg(unix)]
#[test]
fn a_time_that_the_clock_shows_twice_or_never_still_cuts_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let font = crate::fixtures::font_into(dir.path(), &["--family", "Demo"], &[]);
    // Central European time: forward on the last Sunday of March at 02:00,
    // back on the last Sunday of October at 03:00.
    let zone = Some("CET-1CEST,M3.5.0,M10.5.0/3");
    let read = |flag: &str, value: &str| {
        let reply = ok_in(zone, &font, &["history", flag, value]);
        reply[&flag[2..]].as_str().unwrap().to_owned()
    };
    assert_eq!(
        read("--since", "2026-10-25T02:30"),
        "2026-10-25T02:30:00+02:00"
    );
    assert_eq!(
        read("--until", "2026-10-25T02:30"),
        "2026-10-25T02:30:59+01:00"
    );
    assert_eq!(
        read("--since", "2026-03-29T02:30"),
        "2026-03-29T03:00:00+02:00"
    );
    assert_eq!(
        read("--until", "2026-03-29T02:30"),
        "2026-03-29T01:59:59+01:00"
    );
    // The day of 23 hours and the day of 25 are each one whole day.
    assert_eq!(read("--since", "2026-03-29"), "2026-03-29T00:00:00+01:00");
    assert_eq!(read("--until", "2026-03-29"), "2026-03-29T23:59:59+02:00");
    assert_eq!(read("--until", "2026-10-25"), "2026-10-25T23:59:59+01:00");
}
