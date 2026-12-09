//! Blackbox UI test: Edit > History… is how a person watches what an agent
//! did to the font and takes it back. The sheet lists the changes newest
//! first, as `loveletter history` does, with who made each one, and it
//! follows the font: changes that an agent makes from the CLI while the
//! sheet is up appear in it. Undo Back to This Change on an older change
//! takes back that change and every change after it, as `undo --id` does
//! for each, and the list then marks them undone, as `history` does.
//!
//! Each row says when its change was made, as `history` does in `when`. The
//! app writes that time with the system's own formatter, so the scenario
//! cannot know the text. It checks that each row shows a time in words, and
//! that a screen reader reads the time with the row.
//!
//! Since and Until, above the list, cut it to a stretch of days, as
//! `history --since` and `--until` do. Each app takes a date the way of its
//! system: a check box and a date field on the Mac, and a text field with
//! a calendar beside it on Linux and on Windows. The text field reads a day
//! as the CLI writes one, and as the person's locale writes one, and shows
//! it in the locale's form after Enter. The scenario asks the system for
//! that form by another road than the app's (`short_date`).
//!
//! The list shows the newest 50 changes of the stretch. When the stretch
//! holds more, a line under the list says how many, as `history` says in
//! `in_range`.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The list as the sheet shows it after the agent's two changes.
fn listed(applied: bool) -> String {
    ids::history_value(&[
        ids::history_line(2, "derive glyph o", "agent", applied),
        ids::history_line(1, "derive glyph n", "agent", applied),
    ])
}

/// Whether a cell of the History sheet says when a change was made: a
/// short text with a number in it that is not the count of seconds that the
/// font keeps (`at`), and not the text that the CLI gives (`when`).
fn is_a_time_in_words(text: &str) -> bool {
    let text = text.trim();
    let count = text.chars().count();
    (3..=30).contains(&count)
        && text.chars().any(char::is_numeric)
        && !text.chars().all(|c| c.is_ascii_digit())
        && !text.contains('T')
}

/// The row at `index` says when its change was made, and a screen reader
/// reads that with the row's line.
fn row_says_when(index: usize, line: String) -> Vec<Step> {
    let row = leak(ids::history_row(index));
    let when = leak(ids::history_when(index));
    vec![
        Step::ExpectValueThat(when, is_a_time_in_words, "a time in words"),
        Step::ExpectNotHeard(row),
        Step::ExpectHeard(row, line),
        Step::ExpectHeardValueOf(row, when),
    ]
}

fn open_history() -> Vec<Step> {
    vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_HISTORY),
        Step::ExpectPresent(ids::HISTORY_SHEET),
    ]
}

#[test]
fn history_lists_an_agents_changes_and_undoes_back_to_the_one_chosen() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    // A new font has no history.
    assert_eq!(cli_ok(Some(&ds), &["history"])["cursor"], 0);

    let mut steps = open_history();
    steps.extend([
        Step::ExpectValue(ids::HISTORY_TABLE, ids::history_value(&[])),
        // The list leaves no change out, so no line says how many.
        Step::ExpectGone(ids::HISTORY_COUNT),
        // Nothing is chosen, so there is nothing to undo yet.
        Step::ExpectEnabled(ids::HISTORY_UNDO, false),
        // An agent works on the font while the sheet is up.
        Step::Cli(&["--actor", "agent", "glyph", "derive", "n"]),
        Step::Cli(&["--actor", "agent", "glyph", "derive", "o"]),
        Step::AwaitValue(ids::HISTORY_TABLE, listed(true)),
        Step::ExpectCli(&["history"], "/entries/0/summary", json!("derive glyph o")),
        Step::ExpectCli(&["history"], "/entries/1/summary", json!("derive glyph n")),
    ]);
    // Each row carries the time of its own change, newest first.
    steps.extend(row_says_when(
        0,
        ids::history_line(2, "derive glyph o", "agent", true),
    ));
    steps.extend(row_says_when(
        1,
        ids::history_line(1, "derive glyph n", "agent", true),
    ));
    steps.extend([
        // The older change, and with it the newer one, comes back out.
        Step::Press(leak(ids::history_row(1))),
        Step::Press(ids::HISTORY_UNDO),
        Step::ExpectCli(&["history"], "/cursor", json!(0)),
        Step::ExpectCli(&["history"], "/entries/0/applied", json!(false)),
        Step::ExpectCli(&["history"], "/entries/1/applied", json!(false)),
        Step::AwaitValue(ids::HISTORY_TABLE, listed(false)),
        // An undone change cannot be undone again.
        Step::Press(leak(ids::history_row(1))),
        Step::ExpectEnabled(ids::HISTORY_UNDO, false),
        Step::Press(ids::HISTORY_CLOSE),
        Step::ExpectGone(ids::HISTORY_SHEET),
    ]);
    let scenario = Scenario {
        name: "history",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    // The GUI's undo is the CLI's: the font holds neither derived glyph.
    let history = cli_ok(Some(&ds), &["history"]);
    assert_eq!(history["cursor"], 0, "{history}");
}

/// The list when the dates leave no change.
fn nothing_in_these_days() -> String {
    ids::history_value_between(&[], true)
}

/// How many changes `history` lists for the font with these flags.
fn in_range(font: &Path, flags: &[&str]) -> u64 {
    let mut args = vec!["history"];
    args.extend(flags);
    cli_ok(Some(font), &args)["in_range"].as_u64().unwrap()
}

/// `day` (`2026-11-14`) as this system writes a short date, with the year
/// in full, asked of the system by another road than the app's. On Linux
/// `locale d_fmt` gives the C library's format of a short date, and this
/// function fills it in. On Windows PowerShell writes the day with the
/// short date of the person's locale. The Mac's date field takes no text,
/// so the scenario needs no such text there.
fn short_date(day: &str) -> String {
    let date = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap();
    let asked = match Platform::current() {
        Platform::MacOs => return day.to_string(),
        Platform::Linux => std::process::Command::new("locale").arg("d_fmt").output(),
        Platform::Windows => std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!("([datetime]'{day}').ToString('d')"),
            ])
            .output(),
    };
    let output = asked.unwrap_or_else(|e| panic!("the system did not write {day}: {e}"));
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    assert!(
        output.status.success() && !text.is_empty(),
        "the system did not write {day}: {output:?}"
    );
    if Platform::current() == Platform::Windows {
        return text;
    }
    // The format's own letters: the day, the month and the year as numbers.
    // The app writes the year in full where the format has two digits.
    use chrono::Datelike;
    let mut written = String::new();
    let mut letters = text.chars();
    while let Some(c) = letters.next() {
        if c != '%' {
            written.push(c);
            continue;
        }
        match letters.next() {
            Some('d') => written.push_str(&format!("{:02}", date.day())),
            Some('e') => written.push_str(&format!("{:2}", date.day())),
            Some('m') => written.push_str(&format!("{:02}", date.month())),
            Some('y' | 'Y') => written.push_str(&format!("{:04}", date.year())),
            other => panic!("the scenario cannot fill in %{other:?} of the format `{text}`"),
        }
    }
    written
}

#[test]
fn history_is_cut_to_the_days_from_since_to_until() {
    // The scenario takes the day once, here, before any change, and uses it
    // for every check and every cut. Its changes are made from now on, so
    // they are of this day, or of the next one when midnight passes during
    // the run. Every cut below is right in both cases: the stretch from
    // this day to the next holds every change, and the days before this one
    // and after the next hold none.
    let today = chrono::Local::now().date_naive();
    let day = |offset: i64| (today + chrono::Duration::days(offset)).to_string();
    let (earlier, today, next, later) = (day(-1), day(0), day(1), day(2));

    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    for glyph in ["n", "o"] {
        cli_ok(Some(&ds), &["--actor", "agent", "glyph", "derive", glyph]);
    }
    // The CLI says what each cut leaves.
    assert_eq!(in_range(&ds, &["--since", &today]), 2);
    assert_eq!(in_range(&ds, &["--since", &later]), 0);
    assert_eq!(in_range(&ds, &["--until", &earlier]), 0);
    assert_eq!(in_range(&ds, &["--until", &next]), 2);

    let all = || Step::AwaitValue(ids::HISTORY_TABLE, listed(true));
    let none = || Step::AwaitValue(ids::HISTORY_TABLE, nothing_in_these_days());
    let on = |platform: Platform, steps: Vec<Step>| {
        steps
            .into_iter()
            .map(move |step| Step::OnlyOn(platform, Box::new(step)))
    };
    let mut steps = open_history();
    steps.push(all());
    // A screen reader reads each date by its name, on every system.
    for (control, name) in [(ids::HISTORY_SINCE, "Since"), (ids::HISTORY_UNTIL, "Until")] {
        steps.push(Step::ExpectNotHeard(control));
        steps.push(Step::ExpectHeard(control, name.into()));
    }
    // The Mac: a check box turns a date on. Its field starts at the day on
    // which the sheet opened, so each step sets the day before it reads the
    // list.
    steps.extend(on(
        Platform::MacOs,
        vec![
            Step::ExpectEnabled(ids::HISTORY_SINCE, false),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::Press(ids::HISTORY_SINCE_ON)),
            ),
            Step::ExpectEnabled(ids::HISTORY_SINCE, true),
            Step::Set(ids::HISTORY_SINCE, today.clone()),
            all(),
            Step::Set(ids::HISTORY_SINCE, later.clone()),
            none(),
            Step::Set(ids::HISTORY_SINCE, today.clone()),
            all(),
            Step::Set(ids::HISTORY_SINCE, later.clone()),
            none(),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::Press(ids::HISTORY_SINCE_ON)),
            ),
            all(),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::Press(ids::HISTORY_UNTIL_ON)),
            ),
            Step::Set(ids::HISTORY_UNTIL, next.clone()),
            all(),
            Step::Set(ids::HISTORY_UNTIL, earlier.clone()),
            none(),
            // Tab goes through the dates in the order of the layout: from
            // the Since date to the check box of Until, and on to its date.
            // Shift and Tab goes back. The Mac gives Tab to a check box
            // when Keyboard navigation is on in its settings, as it is in
            // the VM of these runs.
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::Press(ids::HISTORY_SINCE_ON)),
            ),
            Step::Focus(ids::HISTORY_SINCE),
            Step::ExpectFocused(ids::HISTORY_SINCE),
            Step::Key("tab"),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectFocused(ids::HISTORY_UNTIL_ON)),
            ),
            Step::Key("tab"),
            Step::ExpectFocused(ids::HISTORY_UNTIL),
            Step::Key("shift+tab"),
            Step::Key("shift+tab"),
            Step::ExpectFocused(ids::HISTORY_SINCE),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::Press(ids::HISTORY_SINCE_ON)),
            ),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::Press(ids::HISTORY_UNTIL_ON)),
            ),
            all(),
        ],
    ));
    // Linux and Windows: each date is a text field with a button beside it
    // that opens a calendar. A screen reader reads the field by its name,
    // and the driver sets its text as a person types it. The field takes a
    // date as the CLI writes one. A text that is no date cuts nothing, and
    // Enter on it says why, with a day in the locale's form as an example.
    let example = ids::history_date_example("");
    let example = example.trim_end_matches('.').trim_end().to_string();
    for platform in [Platform::Linux, Platform::Windows] {
        steps.extend(on(
            platform,
            vec![
                Step::ExpectNotHeard(ids::HISTORY_SINCE_CALENDAR),
                Step::ExpectHeard(
                    ids::HISTORY_SINCE_CALENDAR,
                    "Choose a day in a calendar".into(),
                ),
                Step::Set(ids::HISTORY_SINCE, today.clone()),
                all(),
                Step::Set(ids::HISTORY_SINCE, later.clone()),
                none(),
                // Enter writes the day back as the system writes a short
                // date, and the list stays cut.
                Step::Focus(ids::HISTORY_SINCE),
                Step::Key("return"),
                Step::ExpectValue(ids::HISTORY_SINCE, short_date(&later)),
                none(),
                Step::ExpectValue(ids::HISTORY_ERROR, String::new()),
                // The field reads a day that is typed in the system's form.
                Step::Set(ids::HISTORY_SINCE, short_date(&today)),
                all(),
                Step::Set(ids::HISTORY_SINCE, short_date(&later)),
                none(),
                // A text that gives no year is no date here: the system's
                // reader would fill the year in, and the list would be cut
                // at a day that the person never named.
                Step::Set(ids::HISTORY_SINCE, "3/4".into()),
                all(),
                Step::Focus(ids::HISTORY_SINCE),
                Step::Key("return"),
                Step::ExpectValueContains(ids::HISTORY_ERROR, "3/4".into()),
                Step::ExpectValueContains(ids::HISTORY_ERROR, example.clone()),
                Step::ExpectValue(ids::HISTORY_SINCE, "3/4".into()),
                Step::Set(ids::HISTORY_SINCE, "14 Nov".into()),
                Step::Focus(ids::HISTORY_SINCE),
                Step::Key("return"),
                Step::ExpectValueContains(ids::HISTORY_ERROR, "14 Nov".into()),
                // With its year, each is a date. The system decides which
                // of two numbers is the month, and what a year of two
                // digits means, and Enter shows what it read.
                Step::Set(ids::HISTORY_SINCE, "03/04/2026".into()),
                Step::Focus(ids::HISTORY_SINCE),
                Step::Key("return"),
                Step::ExpectValue(ids::HISTORY_ERROR, String::new()),
                Step::ExpectValueOneOf(
                    ids::HISTORY_SINCE,
                    vec![short_date("2026-03-04"), short_date("2026-04-03")],
                ),
                // A year of two digits is of this century on every system.
                Step::Set(ids::HISTORY_SINCE, "3/4/26".into()),
                Step::Focus(ids::HISTORY_SINCE),
                Step::Key("return"),
                Step::ExpectValue(ids::HISTORY_ERROR, String::new()),
                Step::ExpectValueOneOf(
                    ids::HISTORY_SINCE,
                    vec![short_date("2026-03-04"), short_date("2026-04-03")],
                ),
                Step::Set(ids::HISTORY_SINCE, "14 Nov 2026".into()),
                Step::Focus(ids::HISTORY_SINCE),
                Step::Key("return"),
                Step::ExpectValue(ids::HISTORY_SINCE, short_date("2026-11-14")),
                // A year of three digits is one that nobody means.
                Step::Set(ids::HISTORY_SINCE, "3/4/326".into()),
                Step::Focus(ids::HISTORY_SINCE),
                Step::Key("return"),
                Step::ExpectValueContains(ids::HISTORY_ERROR, "3/4/326".into()),
                Step::Set(ids::HISTORY_SINCE, later.clone()),
                none(),
                Step::Set(ids::HISTORY_SINCE, "next week".into()),
                Step::Focus(ids::HISTORY_SINCE),
                Step::Key("return"),
                Step::ExpectValueContains(ids::HISTORY_ERROR, "next week".into()),
                Step::ExpectValueContains(ids::HISTORY_ERROR, example.clone()),
                all(),
                Step::Set(ids::HISTORY_SINCE, later.clone()),
                none(),
                Step::ExpectValue(ids::HISTORY_ERROR, String::new()),
                Step::Set(ids::HISTORY_SINCE, String::new()),
                all(),
                Step::Set(ids::HISTORY_UNTIL, earlier.clone()),
                none(),
                Step::Set(ids::HISTORY_UNTIL, next.clone()),
                all(),
                Step::Set(ids::HISTORY_UNTIL, String::new()),
                all(),
                // Tab goes through the dates in the order of the layout,
                // and on to the list.
                Step::Focus(ids::HISTORY_SINCE),
                Step::ExpectFocused(ids::HISTORY_SINCE),
                Step::Key("tab"),
                Step::ExpectFocused(ids::HISTORY_SINCE_CALENDAR),
                Step::Key("tab"),
                Step::ExpectFocused(ids::HISTORY_UNTIL),
                Step::Key("tab"),
                Step::ExpectFocused(ids::HISTORY_UNTIL_CALENDAR),
                Step::Key("tab"),
                Step::ExpectFocused(ids::HISTORY_TABLE),
                Step::Key("shift+tab"),
                Step::ExpectFocused(ids::HISTORY_UNTIL_CALENDAR),
            ],
        ));
    }
    // Linux: a calendar of GTK gives a screen reader, and so the driver, no
    // days to press. The button opens the calendar, and Escape closes it
    // and leaves the sheet open, with the keyboard back in the date's field.
    steps.extend(on(
        Platform::Linux,
        vec![
            Step::Focus(ids::HISTORY_SINCE),
            Step::Press(ids::HISTORY_SINCE_CALENDAR),
            Step::ExpectPresent(ids::HISTORY_SINCE_DAYS),
            Step::Key("escape"),
            Step::ExpectGone(ids::HISTORY_SINCE_DAYS),
            Step::ExpectPresent(ids::HISTORY_SHEET),
            Step::ExpectFocused(ids::HISTORY_SINCE),
        ],
    ));
    // Windows: the days of the calendar are items that a screen reader
    // selects. A day chosen there is written into the field, the calendar
    // closes, and the list follows.
    steps.extend(on(
        Platform::Windows,
        vec![
            Step::Press(ids::HISTORY_SINCE_CALENDAR),
            Step::ExpectPresent(ids::HISTORY_SINCE_DAYS),
            Step::Press(leak(ids::history_day(ids::HISTORY_SINCE_DAYS, &later))),
            Step::ExpectGone(ids::HISTORY_SINCE_DAYS),
            Step::ExpectValue(ids::HISTORY_SINCE, short_date(&later)),
            none(),
            Step::Set(ids::HISTORY_SINCE, String::new()),
            all(),
        ],
    ));
    steps.extend([
        Step::Press(ids::HISTORY_CLOSE),
        Step::ExpectGone(ids::HISTORY_SHEET),
    ]);
    let scenario = Scenario {
        name: "history_dates",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    // The dates cut the list, and change nothing in the font.
    assert_eq!(in_range(&ds, &[]), 2);
}

/// How many changes the sheet lists, as `history` does by default.
const LISTED: usize = 50;

#[test]
fn history_says_how_many_changes_the_list_leaves_out() {
    let today = chrono::Local::now().date_naive();
    let later = (today + chrono::Duration::days(2)).to_string();
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    // Two changes more than the list shows.
    let made = LISTED + 2;
    for kern in 1..=made {
        cli_ok(Some(&ds), &["kern", "set", "A", "V", &format!("-{kern}")]);
    }
    // The CLI says how many changes the stretch holds, and lists the newest.
    let history = cli_ok(Some(&ds), &["history"]);
    let held = usize::try_from(history["in_range"].as_u64().unwrap()).unwrap();
    assert_eq!(held, made, "{history}");
    let newest: Vec<String> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            ids::history_line(
                entry["id"].as_u64().unwrap(),
                entry["summary"].as_str().unwrap(),
                entry["actor"].as_str().unwrap(),
                entry["applied"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(newest.len(), LISTED, "{history}");
    // A count below a thousand is written the same way by every system.
    let count = ids::history_count_line(LISTED, held, |number| number.to_string());
    assert!(count.contains("50") && count.contains("52"), "{count}");

    let mut steps = open_history();
    steps.extend([
        Step::AwaitValue(ids::HISTORY_TABLE, ids::history_value(&newest)),
        Step::ExpectValue(ids::HISTORY_COUNT, count),
        Step::ExpectNotHeard(ids::HISTORY_COUNT),
        // A stretch of days that holds no change leaves nothing out.
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::Press(ids::HISTORY_SINCE_ON)),
        ),
        Step::Set(ids::HISTORY_SINCE, later),
        Step::AwaitValue(ids::HISTORY_TABLE, nothing_in_these_days()),
        Step::ExpectGone(ids::HISTORY_COUNT),
        Step::Press(ids::HISTORY_CLOSE),
        Step::ExpectGone(ids::HISTORY_SHEET),
    ]);
    let scenario = Scenario {
        name: "history_count",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(in_range(&ds, &[]), 52);
}
