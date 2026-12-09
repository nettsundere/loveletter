//! When a change was made, as the desktop writes a time. The font keeps
//! each time as a count of seconds since 1970 (`at` in the reply of
//! `history`). GLib turns that count into text with the formats of the
//! person's locale, so the text follows their language and their calendar.

use gtk4 as gtk;

use gtk::glib::translate::{ToGlibPtr, from_glib_full};
use gtk::prelude::*;
use gtk::{gio, glib};

/// The time of day without seconds, on the clock that the person chose in
/// the desktop's settings (the key `clock-format`, which the desktop's own
/// clock follows). A desktop without that key gets the time as the locale
/// writes it.
fn time_format() -> &'static str {
    let clock = gio::SettingsSchemaSource::default()
        .and_then(|source| source.lookup("org.gnome.desktop.interface", true))
        .filter(|schema| schema.has_key("clock-format"))
        .map(|_| gio::Settings::new("org.gnome.desktop.interface").string("clock-format"));
    match clock.as_deref() {
        Some("12h") => "%-l:%M %p",
        Some("24h") => "%H:%M",
        _ => "%X",
    }
}

fn local(at: u64) -> Option<glib::DateTime> {
    glib::DateTime::from_unix_local(i64::try_from(at).ok()?).ok()
}

fn text(time: &glib::DateTime, format: &str) -> String {
    time.format(format)
        .map(|text| text.trim().to_string())
        .unwrap_or_default()
}

/// The time in as few characters as its day allows: the time of day for a
/// change of today, and the date as the locale writes it (`%x`) for an older
/// change. A count that no calendar holds gives no text.
pub fn short(at: u64) -> String {
    let (Some(then), Ok(now)) = (local(at), glib::DateTime::now_local()) else {
        return String::new();
    };
    if then.ymd() == now.ymd() {
        text(&then, time_format())
    } else {
        text(&then, "%x")
    }
}

/// The date and the time of day as the locale writes them together, for a
/// tooltip, which a screen reader reads as the description.
pub fn full(at: u64) -> String {
    local(at).map_or_else(String::new, |then| text(&then, "%c"))
}

/// A day of the calendar: its year, its month from 1 and its day from 1.
pub type Day = (i32, u32, u32);

/// The day that `text` names, as GLib reads a date in the person's locale
/// (`g_date_set_parse`). The locale gives the order of the day and the
/// month, and what a year of two digits means. GLib fills in what a text
/// leaves out, so a text that does not give a day, a month and a year is
/// not read at all. `None` when the text is no such date.
pub fn read_day(text: &str) -> Option<Day> {
    let text = text.trim();
    if !loveletter_ui_ids::history_text_names_a_whole_date(text) {
        return None;
    }
    // The binding's own `Date::set_parse` answers the wrong way round: it
    // refuses a text that GLib read, and accepts one that GLib did not. So
    // this calls GLib itself.
    let mut date = glib::ffi::GDate {
        julian_days: 0,
        flags_dmy: 0,
    };
    // SAFETY: `date` is a cleared date that lives through the calls, and
    // the text is a C string for the length of the call. GLib reads the
    // year, the month and the day only from a date that it calls valid.
    let (year, month, day) = unsafe {
        glib::ffi::g_date_set_parse(&mut date, text.to_glib_none().0);
        if glib::ffi::g_date_valid(&date) == glib::ffi::GFALSE {
            return None;
        }
        (
            glib::ffi::g_date_get_year(&date),
            glib::ffi::g_date_get_month(&date),
            glib::ffi::g_date_get_day(&date),
        )
    };
    let year = loveletter_ui_ids::history_year_as_typed(i32::from(year), text)?;
    Some((year, u32::try_from(month).ok()?, u32::from(day)))
}

/// The day that holds the instant `seconds` (since 1970) on this machine's
/// clock.
pub fn day_at(seconds: i64) -> Option<Day> {
    let then = glib::DateTime::from_unix_local(seconds).ok()?;
    let (year, month, day) = then.ymd();
    Some((year, u32::try_from(month).ok()?, u32::try_from(day).ok()?))
}

/// The short date of the person's locale (`%x`) for a day.
fn short_date((year, month, day): Day) -> Option<String> {
    let noon = glib::DateTime::from_local(
        year,
        i32::try_from(month).ok()?,
        i32::try_from(day).ok()?,
        12,
        0,
        0.0,
    )
    .ok()?;
    Some(text(&noon, "%x"))
}

/// `day` as a date's field shows it: the short date of the person's locale
/// (`%x`), with the year in full even where the locale writes two digits,
/// so that the person sees which year the field read. When that text does
/// not read back as the same day, the field shows the day as the CLI writes
/// it, which always does.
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

/// Today, as [`day_text`] writes a day: the example that an empty date's
/// field shows.
pub fn today_text() -> String {
    glib::DateTime::now_local()
        .ok()
        .and_then(|now| day_at(now.to_unix()))
        .map(day_text)
        .unwrap_or_default()
}

/// A count as the person's locale writes a whole number, with its marks
/// between the thousands: `2,168`.
pub fn count(number: usize) -> String {
    let Ok(number) = std::ffi::c_ulong::try_from(number) else {
        return number.to_string();
    };
    // SAFETY: the format is a constant C string that takes one unsigned
    // long, and one is given. GLib returns a new string, or null, and
    // `from_glib_full` takes the string over and frees it.
    let written: Option<glib::GString> =
        unsafe { from_glib_full(glib::ffi::g_strdup_printf(c"%'lu".as_ptr(), number)) };
    written.map_or_else(|| number.to_string(), |text| text.to_string())
}
