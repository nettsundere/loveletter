//! The "Overshoot and Ink Traps" sheet: one overshoot for all zones, the
//! overshoot of each zone (an empty field derives it from the shared one),
//! ink traps in the crotches, and narrowing where strokes crowd, then Apply.
//! These are the same rules that `loveletter font set-style --rules` sets.

use loveletter_font::{StrokeRules, Zone};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSTextAlignment, NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 420.0;
const HEIGHT: f64 = 434.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct OvershootSheet {
    pub window: Retained<NSWindow>,
    pub all: Retained<NSTextField>,
    /// Each zone's field, top to bottom.
    pub zones: Vec<(Zone, Retained<NSTextField>)>,
    pub ink_traps: Retained<NSButton>,
    pub narrow_where_crowded: Retained<NSButton>,
    error: Retained<NSTextField>,
}

impl OvershootSheet {
    /// Build the sheet filled from `rules`. Buttons send their actions to
    /// `target`, which must respond to `overshootApply:` and `overshootCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, rules: &StrokeRules) -> Self {
        // The caption column fits the width of the captions in the current language.
        let columns = crate::form::Columns::fit(mtm, WIDTH, MARGIN, &[tr!("Overshoot:")], 100.0);
        let crate::form::Columns {
            field_x,
            field_width,
            ..
        } = columns;
        // SAFETY: standard initialiser; `setReleasedWhenClosed(false)` keeps
        // ownership with our Retained handle instead of AppKit.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, HEIGHT)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: see above.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(tr!("Overshoot and Ink Traps")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::OVERSHOOT_SHEET)));

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let all = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Overshoot:"),
            ids::OVERSHOOT_ALL,
            &trim(rules.overshoot),
            "",
        );
        let mut zones = Vec::new();
        for (zone, id, caption) in ids::overshoot_zone_fields() {
            y -= ROW_HEIGHT + ROW_GAP;
            let field = Self::row(
                mtm,
                columns,
                &window,
                y,
                caption,
                id,
                &ids::overshoot_zone_text(rules, zone),
                &ids::overshoot_zone_placeholder(rules, zone),
            );
            zones.push((zone, field));
        }
        y -= ROW_HEIGHT + ROW_GAP / 2.0;
        let hint = crate::form::caption(
            mtm,
            tr!("Empty zones are derived from the overshoot."),
            field_x,
            y,
            field_width,
            NSTextAlignment::Left,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        // SAFETY: the checkbox has no target; its state is read on Apply.
        let ink_traps = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Ink traps in crotches")),
                None,
                None,
                mtm,
            )
        };
        ink_traps.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        ink_traps.setState(if rules.ink_traps {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        ink_traps.setAccessibilityIdentifier(Some(&NSString::from_str(ids::INK_TRAPS)));
        y -= ROW_HEIGHT + ROW_GAP;
        // SAFETY: the checkbox has no target; its state is read on Apply.
        let narrow_where_crowded = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Narrow strokes where they crowd")),
                None,
                None,
                mtm,
            )
        };
        narrow_where_crowded.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        narrow_where_crowded.setState(if rules.narrow_where_crowded {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        narrow_where_crowded
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::NARROW_WHERE_CROWDED)));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, y - ROW_GAP / 2.0 - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::OVERSHOOT_ERROR)));

        // SAFETY: every selector is implemented by `target`, which outlives the sheet.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Apply")),
                Some(target),
                Some(sel!(overshootApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::OVERSHOOT_APPLY)));
        // SAFETY: as for `apply`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(overshootCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::OVERSHOOT_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&hint);
            content.addSubview(&ink_traps);
            content.addSubview(&narrow_where_crowded);
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&all));

        OvershootSheet {
            window,
            all,
            zones,
            ink_traps,
            narrow_where_crowded,
            error,
        }
    }

    /// A labelled editable text field on one row of the form.
    // The columns are passed next to the window and the row. That is one
    // argument more than the lint allows, and a struct of the three would
    // have no meaningful name.
    #[allow(clippy::too_many_arguments)]
    fn row(
        mtm: MainThreadMarker,
        columns: crate::form::Columns,
        window: &NSWindow,
        y: f64,
        label: &str,
        id: &str,
        text: &str,
        placeholder: &str,
    ) -> Retained<NSTextField> {
        let caption = crate::form::caption(
            mtm,
            label,
            MARGIN,
            y,
            columns.label_width,
            NSTextAlignment::Right,
        );
        let field = NSTextField::textFieldWithString(&NSString::from_str(text), mtm);
        field.setFrame(NSRect::new(
            NSPoint::new(columns.field_x, y),
            NSSize::new(columns.field_width, ROW_HEIGHT),
        ));
        if !placeholder.is_empty() {
            field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
        }
        field.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        field.setAccessibilityLabel(Some(&NSString::from_str(
            label.trim_end_matches([':', '：']),
        )));
        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&field);
        }
        field
    }

    /// The style's rules with the values of the sheet's fields, or the reason
    /// why the fields cannot be used.
    pub fn rules(&self, current: &StrokeRules) -> Result<StrokeRules, String> {
        let zones: Vec<(Zone, String)> = self
            .zones
            .iter()
            .map(|(zone, field)| (*zone, field.stringValue().to_string()))
            .collect();
        ids::overshoot_rules(
            current,
            &self.all.stringValue().to_string(),
            &zones,
            self.ink_traps.state() == NSControlStateValueOn,
            self.narrow_where_crowded.state() == NSControlStateValueOn,
        )
    }

    /// Show why Apply was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}

fn trim(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}
