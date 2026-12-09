//! The dates that cut a list of changes to a stretch of time: `history
//! --since` and `--until` in the CLI, and the Since and Until dates of the
//! apps' History lists. The font keeps the time of each change as a count
//! of seconds since 1970, and a date names a whole day on the clock of the
//! machine that reads it. [`bound`] reads the date, and every surface reads
//! it here, so the CLI and the apps cannot disagree about where a day
//! starts or ends.

use chrono::offset::LocalResult;
use chrono::{Duration, FixedOffset, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike};

use crate::error::{Error, ErrorCode, Result};

/// What `--since` and `--until` accept, as the error's next step.
const DATE_HINT: &str = "Give a date such as 2026-11-14 (the whole day, in this machine's time zone), or a date and time such as 2026-11-14T18:48 or 2026-11-14T18:48:05+03:00.";

/// Which end of the time that a text names: a date names a whole day, and a
/// time without seconds names a whole minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// The first second of it, for `--since`.
    First,
    /// The last second of it, for `--until`.
    Last,
}

/// One end of the stretch of time that `history` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bound {
    /// Seconds since 1970. A date before 1970 gives a negative count.
    pub seconds: i64,
}

impl Bound {
    /// Whether a change made at `at` is at this bound or later.
    pub fn is_at_or_before(self, at: u64) -> bool {
        i64::try_from(at).is_ok_and(|at| self.seconds <= at)
    }

    /// Whether a change made at `at` is at this bound or earlier.
    pub fn is_at_or_after(self, at: u64) -> bool {
        i64::try_from(at).is_ok_and(|at| at <= self.seconds)
    }
}

/// Read the value of `flag` (`--since` or `--until`): a date, or a date and
/// a time, with or without an offset. Without an offset, the time is on
/// this machine's clock.
pub fn bound(text: &str, flag: &str, edge: Edge) -> Result<Bound> {
    read(text.trim(), edge)
        .map(|seconds| Bound { seconds })
        .ok_or_else(|| {
            Error::new(
                ErrorCode::Usage,
                format!("loveletter does not read `{text}` as a date for {flag}"),
            )
            .with_detail("value", text)
            .with_hint(DATE_HINT)
        })
}

/// The bound that a whole day gives: its first second for a list that
/// starts on that day, and its last second for a list that ends on it, on
/// this machine's clock. A date field of an app gives the day as three
/// numbers, and [`bound`] reads `2026-11-14` to the same bound. `None` for
/// numbers that name no day.
pub fn day_bound(year: i32, month: u32, day: u32, edge: Edge) -> Option<Bound> {
    let seconds = whole_day(NaiveDate::from_ymd_opt(year, month, day)?, edge)?;
    Some(Bound { seconds })
}

/// The bound that the day which holds `instant` gives, as [`day_bound`]
/// gives it for that day. `instant` counts seconds since 1970. A date field
/// of a system gives the day as an instant within it. `None` for an instant
/// that no calendar holds.
pub fn day_bound_at(instant: i64, edge: Edge) -> Option<Bound> {
    let date = Local.timestamp_opt(instant, 0).single()?.date_naive();
    Some(Bound {
        seconds: whole_day(date, edge)?,
    })
}

/// The day that holds `instant` on this machine's clock, as [`bound`]
/// reads a day: `2026-11-14`. `instant` counts seconds since 1970. A
/// calendar of a system gives the chosen day as an instant within it, and
/// an app writes this text into the date's field.
pub fn day_text_at(instant: i64) -> Option<String> {
    let date = Local.timestamp_opt(instant, 0).single()?.date_naive();
    Some(date.format("%Y-%m-%d").to_string())
}

/// The first or the last second of `date` on this machine's clock.
fn whole_day(date: NaiveDate, edge: Edge) -> Option<i64> {
    let midnight =
        |date: NaiveDate| Some(on_this_clock(date.and_hms_opt(0, 0, 0)?, Edge::First)?.0);
    match edge {
        Edge::First => midnight(date),
        Edge::Last => Some(midnight(date.succ_opt()?)? - 1),
    }
}

fn read(text: &str, edge: Edge) -> Option<i64> {
    if !text.is_ascii() || text.len() < 10 {
        return None;
    }
    let (date, rest) = text.split_at(10);
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    if rest.is_empty() {
        return whole_day(date, edge);
    }
    // A `T` stands between the date and the time, or a space, as a commit
    // shows it.
    let rest = rest
        .strip_prefix(['T', 't'])
        .or_else(|| rest.strip_prefix(' '))?;
    let offset_at = rest.find(['Z', 'z', '+', '-']);
    let (time, offset) = match offset_at {
        Some(i) => (rest[..i].trim_end(), Some(&rest[i..])),
        None => (rest, None),
    };
    // A time with seconds names one second; without them, a whole minute.
    let (time, length) = match time.len() {
        5 => (chrono::NaiveTime::parse_from_str(time, "%H:%M").ok()?, 60),
        8 => (chrono::NaiveTime::parse_from_str(time, "%H:%M:%S").ok()?, 1),
        _ => return None,
    };
    let naive = date.and_time(time);
    let (first, shown) = match offset {
        Some(offset) => (
            offset_of(offset)?
                .from_local_datetime(&naive)
                .single()?
                .timestamp(),
            true,
        ),
        None => on_this_clock(naive, edge)?,
    };
    Some(match edge {
        Edge::First => first,
        // No change was made at a time that the clock never showed, so the
        // list ends with the last second before the jump.
        Edge::Last if !shown => first - 1,
        Edge::Last => first + length - 1,
    })
}

/// `Z`, `+03:00`, `+0300` or `+03` as an offset from UTC.
fn offset_of(text: &str) -> Option<FixedOffset> {
    if text.eq_ignore_ascii_case("z") {
        return FixedOffset::east_opt(0);
    }
    let (sign, digits) = match text.split_at(1) {
        ("+", digits) => (1, digits),
        ("-", digits) => (-1, digits),
        _ => return None,
    };
    let (hours, minutes) = match digits.len() {
        2 => (digits, "00"),
        4 => digits.split_at(2),
        5 if &digits[2..3] == ":" => (&digits[..2], &digits[3..]),
        _ => return None,
    };
    let all_digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(hours) || !all_digits(minutes) {
        return None;
    }
    let (hours, minutes): (i32, i32) = (hours.parse().ok()?, minutes.parse().ok()?);
    if hours > 23 || minutes > 59 {
        return None;
    }
    FixedOffset::east_opt(sign * (hours * 3600 + minutes * 60))
}

/// The instant at which this machine's clock shows `naive`, in seconds
/// since 1970, and whether the clock shows that time at all. When the clock
/// shows it twice (it was set back an hour), `edge` chooses the first or the
/// last of the two. When the clock never shows it (it was set forward over
/// it), the answer is the first instant after the jump, and `false`.
fn on_this_clock(naive: NaiveDateTime, edge: Edge) -> Option<(i64, bool)> {
    let mut later = naive;
    // A clock is set forward by an hour, and nowhere by more than a day.
    for _ in 0..=24 * 60 {
        match Local.from_local_datetime(&later) {
            LocalResult::Single(t) => return Some((t.timestamp(), later == naive)),
            LocalResult::Ambiguous(one, other) => {
                let (one, other) = (one.timestamp(), other.timestamp());
                let instant = match edge {
                    Edge::First => one.min(other),
                    Edge::Last => one.max(other),
                };
                return Some((instant, later == naive));
            }
            LocalResult::None => {
                // Step to the start of the next minute.
                later = later.checked_add_signed(Duration::minutes(1))?;
                later = later.date().and_hms_opt(later.hour(), later.minute(), 0)?;
            }
        }
    }
    None
}
