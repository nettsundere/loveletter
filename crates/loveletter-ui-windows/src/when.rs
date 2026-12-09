//! When a change was made, as Windows writes a time. The font keeps each
//! time as a count of seconds since 1970 (`at` in the reply of `history`).
//! The system's formatter turns that count into text, so the text follows
//! the person's language, their 12-hour or 24-hour clock and their calendar.

use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use windows_core::{BSTR, HSTRING, Interface, PCWSTR, Result, factory, imp};

use crate::bindings::*;

/// The seconds from the start of 1601, where Windows starts to count, to
/// the start of 1970.
const SECONDS_BEFORE_1970: i64 = 11_644_473_600;

/// `at` as Windows counts time: in steps of 100 nanoseconds since 1601.
/// `None` for a count that is too large for that.
fn instant(at: u64) -> Option<DateTime> {
    let universal_time = i64::try_from(at)
        .ok()?
        .checked_add(SECONDS_BEFORE_1970)?
        .checked_mul(10_000_000)?;
    Some(DateTime { universal_time })
}

/// An instant of Windows as the font counts time: in seconds since 1970.
pub fn seconds(instant: DateTime) -> i64 {
    instant.universal_time.div_euclid(10_000_000) - SECONDS_BEFORE_1970
}

/// A count of seconds since 1970 as an instant of Windows.
pub fn instant_of(seconds: i64) -> Option<DateTime> {
    let universal_time = seconds
        .checked_add(SECONDS_BEFORE_1970)?
        .checked_mul(10_000_000)?;
    Some(DateTime { universal_time })
}

/// `instant` written by the template `template`, in the person's language
/// and on their clock.
fn written(template: &str, instant: DateTime) -> Result<String> {
    DateTimeFormatter::CreateDateTimeFormatter(template)?.Format(instant)
}

/// The time in as few characters as its day allows: the time of day for a
/// change of today, the day and the month for an older change of this year,
/// and the day, the month and the year for a change of another year. A
/// count that no calendar holds gives no text.
pub fn short(at: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (Some(then), Some(now)) = (instant(at), instant(now)) else {
        return String::new();
    };
    // Two instants are on the same day, or in the same year, when the
    // system writes the same date, or the same year, for both. So the
    // person's own calendar and time zone decide it.
    let same = |template: &str| {
        matches!(
            (written(template, then), written(template, now)),
            (Ok(one), Ok(other)) if one == other
        )
    };
    let template = if same("shortdate") {
        "shorttime"
    } else if same("year") {
        "month.abbreviated day"
    } else {
        "month.abbreviated day year"
    };
    written(template, then).unwrap_or_default()
}

/// The whole date and the time of day, for a tooltip and for a screen
/// reader's help.
pub fn full(at: u64) -> String {
    instant(at)
        .and_then(|then| written("longdate shorttime", then).ok())
        .unwrap_or_default()
}

/// A day of the calendar: its year, its month from 1 and its day from 1.
pub type Day = (i32, u32, u32);

/// The locale that the person chose for dates and numbers in the settings
/// of Windows (`LOCALE_USER_DEFAULT`).
const PERSONS_LOCALE: LCID = 0x0400;
/// Read or write the date alone, without a time of day
/// (`VAR_DATEVALUEONLY`).
const DATE_ONLY: u32 = 2;

/// The day from which Windows counts the days of a date in a variant.
fn first_counted_day() -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(1899, 12, 30)
}

fn day_of(date: NaiveDate) -> Day {
    (date.year(), date.month(), date.day())
}

/// The day that `text` names, as Windows reads a date in the person's
/// locale (`VarDateFromStr`). The locale gives the order of the day and the
/// month, and what a year of two digits means. Windows fills in what a
/// text leaves out, so a text that does not give a day, a month and a year
/// is not read at all. `None` when the text is no such date.
pub fn read_day(text: &str) -> Option<Day> {
    if !loveletter_ui_ids::history_text_names_a_whole_date(text) {
        return None;
    }
    let typed = text.trim();
    let text = HSTRING::from(typed);
    let mut days = 0.0_f64;
    // SAFETY: `text` is a string that ends in a zero and outlives the call,
    // and the call writes one number to `days`.
    let read =
        unsafe { VarDateFromStr(PCWSTR(text.as_ptr()), PERSONS_LOCALE, DATE_ONLY, &mut days) };
    // A text that holds only a time of day reads as day 0: it names no day.
    if read.is_err() || !days.is_finite() || days < 1.0 {
        return None;
    }
    // A date holds far fewer days than a whole number can count.
    let days = chrono::Days::new(days.floor() as u64);
    let (year, month, day) = day_of(first_counted_day()?.checked_add_days(days)?);
    let year = loveletter_ui_ids::history_year_as_typed(year, typed)?;
    // The year may have moved to a year in which the month lacks this day
    // (29 February).
    NaiveDate::from_ymd_opt(year, month, day).map(day_of)
}

/// `day` as Windows writes a short date in the person's locale
/// (`VarBstrFromDate`), which is the form that [`read_day`] reads.
fn short_date((year, month, day): Day) -> Option<String> {
    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    let days = date.signed_duration_since(first_counted_day()?).num_days();
    let mut written = std::ptr::null_mut();
    // SAFETY: the call writes one string to `written`, or leaves it null.
    let wrote = unsafe { VarBstrFromDate(days as f64, PERSONS_LOCALE, DATE_ONLY, &mut written) };
    // SAFETY: `written` is null or the string that the call made, which
    // nothing else owns. The `BSTR` frees it when it goes.
    let written = unsafe { BSTR::from_raw(written.cast()) };
    wrote.is_ok().then(|| String::from_utf16_lossy(&written))
}

/// `day` as a date's field shows it: the short date of the person's locale,
/// with the year in full even where the locale writes two digits, so that
/// the person sees which year the field read. When that text does not read
/// back as the same day, the field shows the day as the CLI writes it,
/// which always does.
pub fn day_text(day: Day) -> String {
    let shown = short_date(day)
        .zip(short_date((2033, 11, 22)))
        .map(|(short, probe)| {
            loveletter_ui_ids::history_date_with_full_year(&short, &probe, day.0)
        });
    match shown {
        // A year of fewer than four digits is shown as the CLI writes it
        // (`0026-03-04`), so that it is not taken for a year of this century.
        Some(shown) if day.0 >= 1000 && read_day(&shown) == Some(day) => shown,
        _ => format!("{:04}-{:02}-{:02}", day.0, day.1, day.2),
    }
}

/// The day that holds the instant `seconds` (since 1970) on this machine's
/// clock.
pub fn day_at(seconds: i64) -> Option<Day> {
    Some(day_of(
        Local.timestamp_opt(seconds, 0).single()?.date_naive(),
    ))
}

/// Today, as [`day_text`] writes a day: the example that an empty date's
/// field shows.
pub fn today_text() -> String {
    day_text(day_of(Local::now().date_naive()))
}

/// A count as the person's system writes a whole number, with its marks
/// between the thousands: `2,168`.
pub fn count(number: usize) -> String {
    let written = || -> Result<String> {
        let formatter = factory::<DecimalFormatter, imp::IGenericFactory>()?
            .ActivateInstance::<DecimalFormatter>()?;
        let options = formatter.cast::<INumberFormatterOptions>()?;
        options.SetIsGrouped(true)?;
        options.SetFractionDigits(0)?;
        formatter.FormatUInt(number as u64)
    };
    written().unwrap_or_else(|_| number.to_string())
}
