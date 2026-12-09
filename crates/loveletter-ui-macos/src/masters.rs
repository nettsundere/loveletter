//! The "Masters" sheet: the axes and masters that a variable font is built
//! from. These are the same inputs that `loveletter font set-axes`,
//! `font set-master` and `font remove-master` take, one line each.

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSTextAlignment, NSTextField, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 600.0;
const HEIGHT: f64 = 340.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;
const LIST_HEIGHT: f64 = 96.0;

#[derive(Debug, Clone)]
pub struct MastersSheet {
    pub window: Retained<NSWindow>,
    axes: Retained<NSTextField>,
    list: Retained<NSTextField>,
    name: Retained<NSTextField>,
    location: Retained<NSTextField>,
    pen_width: Retained<NSTextField>,
    error: Retained<NSTextField>,
}

impl MastersSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `mastersSetAxes:`, `masterSet:`, `masterRemove:` and
    /// `mastersClose:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, axes: &str, list: &str) -> Self {
        // The caption column is as wide as the captions in the current
        // language.
        let columns =
            crate::form::Columns::fit(mtm, WIDTH, MARGIN, &[tr!("Axes:"), tr!("Master:")], 60.0);
        let crate::form::Columns {
            label_width,
            field_x,
            field_width,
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
        window.setTitle(&NSString::from_str(tr!("Masters")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MASTERS_SHEET)));

        let caption = |title: &str, y: f64| {
            crate::form::caption(mtm, title, MARGIN, y, label_width, NSTextAlignment::Right)
        };
        let field = |text: &str, id: &str, label: &str, x: f64, y: f64, w: f64| {
            let f = NSTextField::textFieldWithString(&NSString::from_str(text), mtm);
            f.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(w, ROW_HEIGHT)));
            f.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            f.setAccessibilityLabel(Some(&NSString::from_str(label)));
            f
        };
        // SAFETY: every selector is implemented by the target, which outlives the sheet.
        let button = |title: &str, id: &str, action: objc2::runtime::Sel, x: f64, y: f64| {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            b.setFrame(NSRect::new(
                NSPoint::new(x, y),
                NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b
        };

        // Axes: one line each, as name, tag, min, default, max.
        let y = HEIGHT - MARGIN - ROW_HEIGHT;
        let axes_caption = caption(tr!("Axes:"), y);
        let axes_field = field(
            axes,
            ids::MASTERS_AXES,
            tr!("Axes, one per line: name tag minimum default maximum"),
            field_x,
            y,
            field_width - BUTTON_WIDTH - 8.0,
        );
        axes_field.setPlaceholderString(Some(ns_string!("Weight wght 400 400 700")));
        let set_axes = button(
            tr!("Set Axes"),
            ids::MASTERS_SET_AXES,
            sel!(mastersSetAxes:),
            WIDTH - MARGIN - BUTTON_WIDTH,
            y - 5.0,
        );

        // What the font has now.
        let list_y = y - 12.0 - LIST_HEIGHT;
        let list_field = NSTextField::wrappingLabelWithString(&NSString::from_str(list), mtm);
        list_field.setFrame(NSRect::new(
            NSPoint::new(field_x, list_y),
            NSSize::new(field_width, LIST_HEIGHT),
        ));
        list_field.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MASTERS_LIST)));
        list_field.setAccessibilityLabel(Some(&NSString::from_str(tr!("Axes and masters"))));

        // One master: name, where it sits, how heavy its pen is.
        let master_y = list_y - 12.0 - ROW_HEIGHT;
        let master_caption = caption(tr!("Master:"), master_y);
        let name_width = 110.0;
        let location_width = 170.0;
        let pen_width_width = 70.0;
        let name_field = field(
            "",
            ids::MASTER_NAME,
            tr!("Master name"),
            field_x,
            master_y,
            name_width,
        );
        name_field.setPlaceholderString(Some(ns_string!("Bold")));
        let location_field = field(
            "",
            ids::MASTER_LOCATION,
            tr!("Master location, axis and value"),
            field_x + name_width + 8.0,
            master_y,
            location_width,
        );
        location_field.setPlaceholderString(Some(ns_string!("Weight 700")));
        let pen_caption = crate::form::caption(
            mtm,
            "pen",
            field_x + name_width + location_width + 16.0,
            master_y,
            30.0,
            NSTextAlignment::Left,
        );
        let pen_field = field(
            "",
            ids::MASTER_PEN_WIDTH,
            tr!("Master pen width"),
            field_x + name_width + location_width + 48.0,
            master_y,
            pen_width_width,
        );
        pen_field.setPlaceholderString(Some(ns_string!("130")));
        let set_master = button(
            tr!("Set Master"),
            ids::MASTER_SET,
            sel!(masterSet:),
            WIDTH - MARGIN - BUTTON_WIDTH,
            master_y - 5.0,
        );

        // Refusals in plain words, then Remove and Close.
        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, master_y - 12.0 - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MASTERS_ERROR)));
        let close = button(
            tr!("Close"),
            ids::MASTERS_CLOSE,
            sel!(mastersClose:),
            WIDTH - MARGIN - BUTTON_WIDTH,
            MARGIN - 6.0,
        );
        close.setKeyEquivalent(ns_string!("\r"));
        let remove = button(
            tr!("Remove Master"),
            ids::MASTER_REMOVE,
            sel!(masterRemove:),
            WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 40.0,
            MARGIN - 6.0,
        );
        remove.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 40.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH + 32.0, BUTTON_HEIGHT),
        ));

        if let Some(content) = window.contentView() {
            for view in [
                &axes_caption,
                &axes_field,
                &list_field,
                &master_caption,
                &name_field,
                &location_field,
                &pen_caption,
                &pen_field,
                &error,
            ] {
                content.addSubview(view);
            }
            for b in [&set_axes, &set_master, &remove, &close] {
                content.addSubview(b);
            }
        }
        window.setInitialFirstResponder(Some(&axes_field));
        MastersSheet {
            window,
            axes: axes_field,
            list: list_field,
            name: name_field,
            location: location_field,
            pen_width: pen_field,
            error,
        }
    }

    pub fn axes_text(&self) -> String {
        self.axes.stringValue().to_string()
    }

    /// Name, location line and pen width as typed.
    pub fn master_fields(&self) -> (String, String, String) {
        (
            self.name.stringValue().to_string(),
            self.location.stringValue().to_string(),
            self.pen_width.stringValue().to_string(),
        )
    }

    pub fn set_axes_text(&self, text: &str) {
        self.axes.setStringValue(&NSString::from_str(text));
    }

    pub fn set_list(&self, text: &str) {
        self.list.setStringValue(&NSString::from_str(text));
    }

    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
