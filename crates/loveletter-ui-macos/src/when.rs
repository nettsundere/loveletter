//! When a change was made, as the Mac writes a time. The font keeps each
//! time as a count of seconds since 1970 (`at` in the reply of `history`).
//! The system's formatter turns that count into text, so the text follows
//! the person's language, their 12-hour or 24-hour clock and their calendar.

use objc2_foundation::{NSCalendar, NSCalendarUnit, NSDate, NSDateFormatter, NSDateFormatterStyle};
use objc2_foundation::{NSNumber, NSNumberFormatter, NSNumberFormatterStyle};
use objc2_foundation::{NSString, ns_string};

fn date(at: u64) -> objc2::rc::Retained<NSDate> {
    // A count of seconds that a history holds is far below 2^53, so the
    // conversion keeps it exact.
    NSDate::dateWithTimeIntervalSince1970(at as f64)
}

/// The time in as few characters as its day allows: the time of day for a
/// change of today, the day and the month for an older change of this year,
/// and the day, the month and the year for a change of another year.
pub fn short(at: u64) -> String {
    let date = date(at);
    let calendar = NSCalendar::currentCalendar();
    let formatter = NSDateFormatter::new();
    if calendar.isDateInToday(&date) {
        formatter.setDateStyle(NSDateFormatterStyle::NoStyle);
        formatter.setTimeStyle(NSDateFormatterStyle::ShortStyle);
    } else if calendar.isDate_equalToDate_toUnitGranularity(
        &date,
        &NSDate::now(),
        NSCalendarUnit::Year,
    ) {
        formatter.setLocalizedDateFormatFromTemplate(ns_string!("MMMd"));
    } else {
        formatter.setLocalizedDateFormatFromTemplate(ns_string!("yMMMd"));
    }
    formatter.stringFromDate(&date).to_string()
}

/// The whole date and the time of day, for a tooltip and for a screen
/// reader's help.
pub fn full(at: u64) -> objc2::rc::Retained<NSString> {
    let formatter = NSDateFormatter::new();
    formatter.setDateStyle(NSDateFormatterStyle::LongStyle);
    formatter.setTimeStyle(NSDateFormatterStyle::ShortStyle);
    formatter.stringFromDate(&date(at))
}

/// A count as the person's system writes a whole number, with its marks
/// between the thousands: `2,168`.
pub fn count(number: usize) -> String {
    NSNumberFormatter::localizedStringFromNumber_numberStyle(
        &NSNumber::new_usize(number),
        NSNumberFormatterStyle::DecimalStyle,
    )
    .to_string()
}
