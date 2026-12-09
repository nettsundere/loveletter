//! The time of a change, as text. The font keeps each time as a count of
//! seconds since 1970 (`at` in the history, `created` on a note), and a
//! reply gives that number for sorting. Beside it the reply gives `when`:
//! the same instant as a date and time with its offset from UTC, in the
//! form that a commit or a note uses (`2026-11-14T18:21:26+03:00`).
//!
//! The text is in the time zone of the machine that answers. A reader
//! compares it with their own notes and commits, which name their days in
//! that zone, and the offset keeps the instant exact for a reader elsewhere.
//! Every reply takes the text from [`when`], and `history --since` and
//! `--until` read a date by the same clock (`loveletter_font::date_bound`),
//! so the two cannot disagree.

use chrono::{DateTime, Local, TimeZone};
use loveletter_font::date_bound::Bound;
use serde_json::Value;

/// The instant `at` (seconds since 1970) as a date and time with the offset
/// of this machine's time zone: `2026-11-14T18:21:26+03:00`. `None` for a
/// number that no calendar holds (a history edited by hand).
pub(crate) fn when(at: u64) -> Option<String> {
    let at = i64::try_from(at).ok()?;
    Some(text_of(&Local.timestamp_opt(at, 0).single()?))
}

/// [`when`] as a reply holds it: the text, or null.
pub(crate) fn when_json(at: u64) -> Value {
    when(at).map_or(Value::Null, Value::String)
}

/// `value` (an object of a reply) with `when` added for the time that its
/// field `field` counts in seconds. A value without that number is returned
/// as it is.
pub(crate) fn with_when(mut value: Value, field: &str) -> Value {
    if let Some(at) = value.get(field).and_then(Value::as_u64)
        && let Some(object) = value.as_object_mut()
    {
        object.insert("when".into(), when_json(at));
    }
    value
}

fn text_of<Zone: TimeZone>(instant: &DateTime<Zone>) -> String
where
    Zone::Offset: std::fmt::Display,
{
    instant.to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// A bound of `history --since` or `--until` as a reply shows it, so that
/// the reader sees how loveletter read the date.
pub(crate) fn bound_json(bound: Bound) -> Value {
    Local
        .timestamp_opt(bound.seconds, 0)
        .single()
        .map_or(Value::Null, |t| Value::String(text_of(&t)))
}
