//! Crate integration test: what the date fields of the History sheet make
//! of a typed year, and which texts they take for a whole date.
#![allow(clippy::expect_used, clippy::unwrap_used)]

// Why not the CLI or the UI: the CLI takes no date in a locale's form, and a
// UI scenario runs in the one locale of its machine. The years below are
// what GLib and Windows answered for the same text in other locales (the
// probe of 2026-11-28), which no scenario on one machine can make them
// answer.

use loveletter_ui_ids::{
    history_date_with_full_year, history_text_names_a_whole_date, history_year_as_typed,
};

#[test]
fn a_year_typed_with_two_digits_is_of_this_century_whatever_the_reader_made_of_it() {
    // GLib in en_US and de_DE read the year 26, in C and en_GB 2026.
    assert_eq!(history_year_as_typed(26, "3/4/26"), Some(2026));
    assert_eq!(history_year_as_typed(2026, "3/4/26"), Some(2026));
    // A reader with a window of years takes 50 as 1950.
    assert_eq!(history_year_as_typed(1950, "3/4/50"), Some(2050));
    assert_eq!(history_year_as_typed(26, "14 Nov 26"), Some(2026));
    assert_eq!(history_year_as_typed(4, "3/4/4"), Some(2004));
}

#[test]
fn a_year_typed_in_full_is_kept() {
    assert_eq!(history_year_as_typed(2026, "03/04/2026"), Some(2026));
    assert_eq!(history_year_as_typed(2026, "26/11/2026"), Some(2026));
    assert_eq!(history_year_as_typed(1999, "14 Nov 1999"), Some(1999));
    assert_eq!(history_year_as_typed(2026, "20261114"), Some(2026));
}

#[test]
fn a_year_that_nobody_means_is_no_date() {
    assert_eq!(history_year_as_typed(26, "3/4/026"), None);
    assert_eq!(history_year_as_typed(326, "3/4/326"), None);
    assert_eq!(history_year_as_typed(14, "Nov 2026"), None);
}

#[test]
fn a_whole_date_gives_a_day_a_month_and_a_year() {
    for text in [
        "3/4/26",
        "03/04/2026",
        "14 Nov 2026",
        "14.11.2026",
        "20261114",
    ] {
        assert!(history_text_names_a_whole_date(text), "{text}");
    }
    for text in ["3/4", "14 Nov", "2026", "next week", "", "18:48"] {
        assert!(!history_text_names_a_whole_date(text), "{text}");
    }
}

#[test]
fn a_short_date_shows_its_year_in_full() {
    assert_eq!(
        history_date_with_full_year("11/30/26", "11/22/33", 2026),
        "11/30/2026"
    );
    assert_eq!(
        history_date_with_full_year("26/11/26", "22/11/33", 2026),
        "26/11/2026"
    );
    assert_eq!(
        history_date_with_full_year("30.11.2026", "22.11.2033", 2026),
        "30.11.2026"
    );
}
