//! The "Make Alternate" sheet: the selected glyph stands in for another glyph
//! under a feature, as `loveletter glyph alternate <glyph> --of <base>
//! --feature <tag> [--name <text>]` makes it. Remove Alternate is `--remove`,
//! and the sheet offers it only while the glyph is an alternate.

use std::cell::RefCell;
use std::collections::BTreeMap;

use loveletter_font::{Alternate, AlternateFeature};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSPopUpButton, NSTextAlignment,
    NSTextField, NSTextFieldDelegate, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 254.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const WIDE_BUTTON_WIDTH: f64 = 140.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// What the sheet starts from: the glyph, what it is now, and the names that
/// the stylistic sets of the font already have.
#[derive(Debug, Clone)]
pub struct AlternateStart {
    pub glyph: String,
    pub current: Option<Alternate>,
    /// The base that the sheet proposes when the glyph is not an alternate
    /// yet: `U` for `U.salt`, when the font has a `U`.
    pub proposed_of: String,
    pub set_names: BTreeMap<String, String>,
}

/// The sheet window and the controls that the app reads back from it.
#[derive(Debug, Clone)]
pub struct AlternateSheet {
    pub window: Retained<NSWindow>,
    pub glyph: String,
    of: Retained<NSTextField>,
    feature: Retained<NSPopUpButton>,
    set_name: Retained<NSTextField>,
    language: Retained<NSPopUpButton>,
    apply: Retained<NSButton>,
    error: Retained<NSTextField>,
    set_names: BTreeMap<String, String>,
    /// The base and feature last checked, so that the hint changes only when
    /// the input does, and a refusal of Apply stays until then.
    checked: std::rc::Rc<RefCell<Option<(String, usize)>>>,
}

impl AlternateSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `alternateApply:`, `alternateRemove:`, `alternateCancel:`
    /// and `alternateFeatureChanged:`. The base field reports typing to
    /// `delegate`.
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        delegate: &ProtocolObject<dyn NSTextFieldDelegate>,
        start: &AlternateStart,
    ) -> Self {
        // The caption column is as wide as the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[
                tr!("Alternate of:"),
                tr!("Feature:"),
                tr!("Language:"),
                tr!("Set name:"),
            ],
            100.0,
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
        window.setTitle(&NSString::from_str(tr!("Make Alternate")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ALTERNATE_SHEET)));

        let caption = |title: &str, y: f64| {
            crate::form::caption(mtm, title, MARGIN, y, label_width, NSTextAlignment::Right)
        };

        // The glyph that it stands in for.
        let y = HEIGHT - MARGIN - ROW_HEIGHT;
        let of_caption = caption(tr!("Alternate of:"), y);
        let of_text = start
            .current
            .as_ref()
            .map_or(start.proposed_of.as_str(), |a| a.of.as_str());
        let of = NSTextField::textFieldWithString(&NSString::from_str(of_text), mtm);
        of.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        of.setPlaceholderString(Some(ns_string!("U")));
        of.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ALTERNATE_OF)));
        of.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "The glyph this one stands in for"
        ))));
        // SAFETY: the delegate is the app delegate, which outlives the sheet.
        unsafe { of.setDelegate(Some(delegate)) };

        // The feature that switches it in.
        let y = y - ROW_GAP - ROW_HEIGHT;
        let feature_caption = caption(tr!("Feature:"), y);
        let feature = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(field_x - 4.0, y - 1.0),
                NSSize::new(field_width + 4.0, 24.0),
            ),
            false,
        );
        let choices = ids::alternate_feature_choices();
        let titles: Vec<Retained<NSString>> = choices
            .iter()
            .map(|f| NSString::from_str(&ids::alternate_feature_title(*f)))
            .collect();
        feature.addItemsWithTitles(&NSArray::from_retained_slice(&titles));
        let selected = start
            .current
            .as_ref()
            .and_then(|a| choices.iter().position(|f| *f == a.feature))
            .unwrap_or(0);
        feature.selectItemAtIndex(selected as isize);
        feature.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ALTERNATE_FEATURE)));
        feature.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "The feature that switches it in"
        ))));
        // SAFETY: the target implements `alternateFeatureChanged:` and outlives the sheet.
        unsafe {
            feature.setTarget(Some(target));
            feature.setAction(Some(sel!(alternateFeatureChanged:)));
        }

        // The own name of a stylistic set, for the menus of the apps that use it.
        let y = y - ROW_GAP - ROW_HEIGHT;
        let name_caption = caption(tr!("Set name:"), y);
        let set_name = NSTextField::textFieldWithString(ns_string!(""), mtm);
        set_name.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        set_name.setPlaceholderString(Some(&NSString::from_str(tr!("Swash capitals"))));
        set_name.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ALTERNATE_SET_NAME)));
        set_name.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "Name of the stylistic set, as apps show it"
        ))));

        // The own form of a language (`locl`): a popup of the locales that it
        // can be for, so that the Japanese 直 is chosen by name instead of
        // being typed as a tag that may not exist.
        let y = y - ROW_GAP - ROW_HEIGHT;
        let language_caption = caption(tr!("Language:"), y);
        let language = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(field_x - 4.0, y - 1.0),
                NSSize::new(field_width + 4.0, 24.0),
            ),
            false,
        );
        let languages = ids::alternate_language_choices();
        let language_titles: Vec<Retained<NSString>> = languages
            .iter()
            .map(|l| NSString::from_str(&ids::locale_title(l)))
            .collect();
        language.addItemsWithTitles(&NSArray::from_retained_slice(&language_titles));
        let selected_language = start
            .current
            .as_ref()
            .and_then(|a| a.language.as_deref())
            .and_then(|current| languages.iter().position(|l| *l == current))
            .unwrap_or(0);
        language.selectItemAtIndex(selected_language as isize);
        language.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ALTERNATE_LANGUAGE)));
        language.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "The OpenType language whose text takes this form"
        ))));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, (y - ROW_GAP - buttons_top - 4.0).max(18.0)),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ALTERNATE_ERROR)));

        // SAFETY: every selector is implemented by `target`, which outlives the sheet.
        let button = |title: &str, id: &str, action: objc2::runtime::Sel, x: f64, w: f64| {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            b.setFrame(NSRect::new(
                NSPoint::new(x, MARGIN - 6.0),
                NSSize::new(w, BUTTON_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b
        };
        let apply = button(
            tr!("Make Alternate"),
            ids::ALTERNATE_APPLY,
            sel!(alternateApply:),
            WIDTH - MARGIN - WIDE_BUTTON_WIDTH,
            WIDE_BUTTON_WIDTH,
        );
        apply.setKeyEquivalent(ns_string!("\r"));
        let cancel = button(
            tr!("Cancel"),
            ids::ALTERNATE_CANCEL,
            sel!(alternateCancel:),
            WIDTH - MARGIN - WIDE_BUTTON_WIDTH - BUTTON_WIDTH - 8.0,
            BUTTON_WIDTH,
        );
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));

        if let Some(content) = window.contentView() {
            content.addSubview(&of_caption);
            content.addSubview(&of);
            content.addSubview(&feature_caption);
            content.addSubview(&feature);
            content.addSubview(&name_caption);
            content.addSubview(&set_name);
            content.addSubview(&language_caption);
            content.addSubview(&language);
            content.addSubview(&error);
            // Remove stands apart on the left, and only while there is
            // something to remove: it undoes the alternate of the glyph.
            if start.current.is_some() {
                let remove = button(
                    tr!("Remove Alternate"),
                    ids::ALTERNATE_REMOVE,
                    sel!(alternateRemove:),
                    MARGIN,
                    WIDE_BUTTON_WIDTH,
                );
                content.addSubview(&remove);
            }
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&of));

        let sheet = AlternateSheet {
            window,
            glyph: start.glyph.clone(),
            of,
            feature,
            set_name,
            language,
            apply,
            error,
            set_names: start.set_names.clone(),
            checked: std::rc::Rc::new(RefCell::new(None)),
        };
        sheet.feature_changed();
        sheet
    }

    /// The glyph named as the base.
    pub fn of(&self) -> String {
        self.of.stringValue().to_string().trim().to_owned()
    }

    /// The feature chosen in the popup.
    pub fn feature(&self) -> AlternateFeature {
        let index = usize::try_from(self.feature.indexOfSelectedItem()).unwrap_or(0);
        ids::alternate_feature_choices()
            .get(index)
            .copied()
            .unwrap_or(AlternateFeature::Salt)
    }

    /// The name of the set, for a stylistic set with a typed name. `None`
    /// keeps the name that it has.
    pub fn set_name(&self) -> Option<String> {
        if !self.feature().is_set() {
            return None;
        }
        let name = self.set_name.stringValue().to_string();
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_owned())
    }

    /// The locale chosen for a `locl` form, as the OpenType language tag that
    /// the form is stored under. `None` for every other feature.
    pub fn language(&self) -> Option<String> {
        if self.feature() != AlternateFeature::Locl {
            return None;
        }
        let index = usize::try_from(self.language.indexOfSelectedItem()).unwrap_or(0);
        ids::alternate_language_choices()
            .get(index)
            .map(|l| (*l).to_owned())
    }

    /// The popup changed. The name field is open only for a stylistic set, and
    /// it shows the name that the set already has. The language field is open
    /// only for `locl`.
    pub fn feature_changed(&self) {
        let feature = self.feature();
        self.language.setEnabled(feature == AlternateFeature::Locl);
        self.set_name.setEnabled(feature.is_set());
        let name = self
            .set_names
            .get(&feature.tag())
            .filter(|_| feature.is_set())
            .cloned()
            .unwrap_or_default();
        self.set_name.setStringValue(&NSString::from_str(&name));
    }

    /// Check the base as it is typed. Make Alternate is offered only for a
    /// glyph that the font has, other than this one, and the line under the
    /// fields explains what is missing. `known` tells whether the font has a
    /// glyph of that name.
    pub fn follow(&self, known: impl Fn(&str) -> bool) {
        let of = self.of();
        let input = (
            of.clone(),
            usize::try_from(self.feature.indexOfSelectedItem()).unwrap_or(0),
        );
        if self.checked.borrow().as_ref() == Some(&input) {
            return;
        }
        *self.checked.borrow_mut() = Some(input);
        let hint = if of.is_empty() {
            Some(tr!("Name the glyph this one stands in for.").to_owned())
        } else if of == self.glyph {
            Some(tr!("A glyph cannot stand in for itself.").to_owned())
        } else if !known(&of) {
            Some(trf!("The font has no glyph {}.", of))
        } else {
            None
        };
        self.apply.setEnabled(hint.is_none());
        self.show_error(hint.as_deref().unwrap_or(""));
    }

    /// Show in the sheet why Make Alternate was refused, so that the user can
    /// fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
