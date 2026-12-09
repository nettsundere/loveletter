//! The "Marks" sheet (Font > Marks…): choose a mark or start a new one, set
//! its kind and the kind's numbers, and see the glyphs that place it. Apply
//! makes the same op that `loveletter font mark set` makes, so every glyph
//! that places the mark updates in one undo step. For a mark of several
//! shapes, the sheet shows and edits the first; the others stay as they are.

use loveletter_font::Shape;
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSPopUpButton, NSTextAlignment,
    NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 360.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 10.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct MarksSheet {
    pub window: Retained<NSWindow>,
    mark: Retained<NSPopUpButton>,
    name: Retained<NSTextField>,
    kind: Retained<NSPopUpButton>,
    captions: [Retained<NSTextField>; 4],
    params: [Retained<NSTextField>; 4],
    used: Retained<NSTextField>,
    error: Retained<NSTextField>,
    /// Delete Mark, enabled while no glyph places the chosen mark.
    delete: Retained<NSButton>,
}

impl MarksSheet {
    /// Build the sheet over the font's marks. Controls send their actions to
    /// `target`, which must respond to `marksChosen:`, `marksKind:`,
    /// `marksApply:`, `marksDelete:` and `marksCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, marks: &[String]) -> Self {
        // The caption column is as wide as the captions in the current
        // language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("Kind:"), tr!("Mark:"), tr!("Name:"), tr!("Used in:")],
            90.0,
        );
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
        window.setTitle(&NSString::from_str(tr!("Marks")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MARKS_SHEET)));

        let caption = |text: &str, y: f64| {
            crate::form::caption(mtm, text, MARGIN, y, label_width, NSTextAlignment::Right)
        };
        let field = |y: f64, id: &str| {
            let f = NSTextField::textFieldWithString(ns_string!(""), mtm);
            f.setFrame(NSRect::new(
                NSPoint::new(field_x, y),
                NSSize::new(field_width, ROW_HEIGHT),
            ));
            f.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            f
        };
        let popup = |y: f64, id: &str, titles: &[String], action| {
            let p = NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                NSRect::new(
                    NSPoint::new(field_x - 4.0, y - 1.0),
                    NSSize::new(field_width + 4.0, 24.0),
                ),
                false,
            );
            let titles: Vec<Retained<NSString>> =
                titles.iter().map(|t| NSString::from_str(t)).collect();
            p.addItemsWithTitles(&NSArray::from_retained_slice(&titles));
            p.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            // SAFETY: the action is implemented by `target`, which outlives
            // the sheet.
            unsafe {
                p.setTarget(Some(target));
                p.setAction(Some(action));
            }
            p
        };

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let mark_caption = caption(tr!("Mark:"), y);
        let mut choices = vec![tr!("New mark").to_string()];
        choices.extend(marks.iter().cloned());
        let mark = popup(y, ids::MARKS_MARK, &choices, sel!(marksChosen:));
        mark.setAccessibilityLabel(Some(&NSString::from_str(tr!("Mark:"))));
        y -= ROW_HEIGHT + ROW_GAP;
        let name_caption = caption(tr!("Name:"), y);
        let name = field(y, ids::MARKS_NAME);
        name.setAccessibilityLabel(Some(&NSString::from_str(tr!("Name:"))));
        y -= ROW_HEIGHT + ROW_GAP;
        let kind_caption = caption(tr!("Kind:"), y);
        let kinds: Vec<String> = ids::MARK_KINDS
            .iter()
            .map(|k| ids::mark_kind_caption(k).to_string())
            .collect();
        let kind = popup(y, ids::MARKS_KIND, &kinds, sel!(marksKind:));
        kind.setAccessibilityLabel(Some(&NSString::from_str(tr!("Kind:"))));
        let mut captions = Vec::new();
        let mut params = Vec::new();
        for id in ids::MARKS_PARAMS {
            y -= ROW_HEIGHT + ROW_GAP;
            captions.push(caption("", y));
            params.push(field(y, id));
        }
        y -= ROW_HEIGHT + ROW_GAP;
        let used_caption = caption(tr!("Used in:"), y);
        let used = NSTextField::labelWithString(ns_string!(""), mtm);
        used.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        used.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MARKS_USED)));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 2.0),
            NSSize::new(field_width, y - ROW_GAP - buttons_top - 2.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MARKS_ERROR)));

        // SAFETY: the selectors are implemented by `target`, which outlives the sheet.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Apply")),
                Some(target),
                Some(sel!(marksApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MARKS_APPLY)));
        // SAFETY: as for `apply`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(marksCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MARKS_CANCEL)));
        // Delete stands apart from Apply and Cancel, on the left, as a
        // destructive button does in a Mac sheet.
        // SAFETY: as for `apply`.
        let delete = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Delete Mark")),
                Some(target),
                Some(sel!(marksDelete:)),
                mtm,
            )
        };
        delete.setFrame(NSRect::new(
            NSPoint::new(MARGIN, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH + 30.0, BUTTON_HEIGHT),
        ));
        delete.setToolTip(Some(&NSString::from_str(tr!(
            "Delete this mark, which no glyph places"
        ))));
        delete.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MARKS_DELETE)));

        if let Some(content) = window.contentView() {
            for view in [
                &mark_caption,
                &name_caption,
                &kind_caption,
                &used_caption,
                &used,
                &error,
            ] {
                content.addSubview(view);
            }
            content.addSubview(&mark);
            content.addSubview(&kind);
            content.addSubview(&name);
            for (c, p) in captions.iter().zip(&params) {
                content.addSubview(c);
                content.addSubview(p);
            }
            content.addSubview(&delete);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&name));

        let to4 = |v: Vec<Retained<NSTextField>>| -> [Retained<NSTextField>; 4] {
            let mut it = v.into_iter();
            // The loop above pushed exactly four of each.
            std::array::from_fn(|_| it.next().unwrap_or_else(|| NSTextField::new(mtm)))
        };
        let sheet = MarksSheet {
            window,
            mark,
            name,
            kind,
            captions: to4(captions),
            params: to4(params),
            used,
            error,
            delete,
        };
        sheet.fill("", None, &[]);
        sheet
    }

    /// Choose the popup's item at `index` (0 is "New mark").
    pub fn select_mark(&self, index: isize) {
        self.mark.selectItemAtIndex(index);
    }

    /// The mark that the popup shows, or `None` for a new one.
    pub fn chosen_mark(&self) -> Option<String> {
        if self.mark.indexOfSelectedItem() <= 0 {
            return None;
        }
        self.mark.titleOfSelectedItem().map(|t| t.to_string())
    }

    /// Show a mark (or an empty new one): its name, its first shape's kind
    /// and numbers, and the glyphs that place it.
    pub fn fill(&self, name: &str, shape: Option<&Shape>, used: &[String]) {
        self.name.setStringValue(&NSString::from_str(name));
        let (kind, values) = shape.map_or(("drop", [None; 4]), |s| s.params());
        let index = ids::MARK_KINDS.iter().position(|k| *k == kind).unwrap_or(0);
        self.kind.selectItemAtIndex(index as isize);
        self.show_kind();
        for (field, v) in self.params.iter().zip(values) {
            let text = v.map(ids::tidy_number).unwrap_or_default();
            field.setStringValue(&NSString::from_str(&text));
        }
        self.used
            .setStringValue(&NSString::from_str(&ids::mark_used_in(used)));
        // Only a mark that exists and that no glyph places can go.
        self.delete
            .setEnabled(self.chosen_mark().is_some() && used.is_empty());
        self.show_error("");
    }

    /// The kind that the popup shows, as `Shape` names it.
    pub fn kind(&self) -> &'static str {
        let i = self.kind.indexOfSelectedItem().max(0) as usize;
        ids::MARK_KINDS.get(i).copied().unwrap_or("drop")
    }

    /// Caption the number fields for the chosen kind; a field the kind does
    /// not use is disabled.
    pub fn show_kind(&self) {
        let captions = ids::mark_param_captions(self.kind());
        for ((caption, field), text) in self.captions.iter().zip(&self.params).zip(captions) {
            caption.setStringValue(&NSString::from_str(text.unwrap_or("")));
            field.setEnabled(text.is_some());
            field.setAccessibilityLabel(Some(&NSString::from_str(text.unwrap_or(""))));
            if text.is_none() {
                field.setStringValue(ns_string!(""));
            }
        }
    }

    /// The name, the kind and its numbers, or the sentence that says what to
    /// fix.
    pub fn read(&self) -> Result<(String, &'static str, [Option<f64>; 4]), String> {
        let name = self.name.stringValue().to_string().trim().to_owned();
        if name.is_empty() {
            return Err(tr!("Name the mark.").to_string());
        }
        let captions = ids::mark_param_captions(self.kind());
        let mut values = [None; 4];
        for ((field, caption), value) in self.params.iter().zip(captions).zip(values.iter_mut()) {
            let Some(caption) = caption else {
                continue;
            };
            let text = field.stringValue().to_string();
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            match text.replace(',', ".").parse::<f64>() {
                Ok(v) => *value = Some(v),
                Err(_) => {
                    return Err(trf!(
                        "Write {} as a number.",
                        caption.trim_end_matches([':', '：'])
                    ));
                }
            }
        }
        Ok((name, self.kind(), values))
    }

    /// Show why Apply was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
