//! Form rows that the sheets and the editor panel use. A caption sits on the
//! same line as its control. The baselines align the way AppKit sets a label
//! beside a 22-point text field.

use objc2::rc::Retained;
use objc2_app_kit::{NSTextAlignment, NSTextField};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};

/// Height of a 13-point label.
pub const CAPTION_HEIGHT: f64 = 17.0;
/// How far a caption sits above the bottom of its row, so that its baseline
/// meets the baseline of the field.
const CAPTION_LIFT: f64 = 3.0;

/// A caption for the control on the row whose bottom is at `y`.
pub fn caption(
    mtm: MainThreadMarker,
    title: &str,
    x: f64,
    y: f64,
    width: f64,
    alignment: NSTextAlignment,
) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(title), mtm);
    label.setAlignment(alignment);
    label.setFrame(NSRect::new(
        NSPoint::new(x, y + CAPTION_LIFT),
        NSSize::new(width, CAPTION_HEIGHT),
    ));
    label
}

/// The width that a caption column needs for `titles` in the current
/// language. It is the width of the widest title in the caption font, plus a
/// small margin, and never less than `least` (the width that the sheet was
/// laid out with in English). The column of a sheet follows its captions, so
/// a Russian or Chinese caption is never cut off where the English one fit.
pub fn caption_column(mtm: MainThreadMarker, titles: &[&str], least: f64) -> f64 {
    let widest = titles
        .iter()
        .map(|title| {
            let label = NSTextField::labelWithString(&NSString::from_str(title), mtm);
            label.sizeToFit();
            label.frame().size.width
        })
        .fold(0.0, f64::max);
    (widest + 4.0).ceil().max(least)
}

/// The two columns of a sheet, computed from its captions. They give where
/// the captions start and how wide they are, and where the controls start
/// and how wide they are. The window is `width` wide with `margin` on each
/// side.
#[derive(Debug, Clone, Copy)]
pub struct Columns {
    pub label_width: f64,
    pub field_x: f64,
    pub field_width: f64,
}

impl Columns {
    pub fn fit(
        mtm: MainThreadMarker,
        width: f64,
        margin: f64,
        titles: &[&str],
        least: f64,
    ) -> Self {
        let label_width = caption_column(mtm, titles, least);
        let field_x = margin + label_width + 8.0;
        Columns {
            label_width,
            field_x,
            field_width: width - field_x - margin,
        }
    }
}
