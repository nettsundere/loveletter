//! The Kerning Groups sheet (Font > Kerning Groups…): choose a group or start
//! one, and see and edit its members. Set makes the op that `loveletter
//! group set` makes; a group with no members is deleted. The groups listed
//! are the ones that `group list` lists.

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSPopUpButton, NSTextAlignment,
    NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 220.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 10.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct GroupsSheet {
    pub window: Retained<NSWindow>,
    group: Retained<NSPopUpButton>,
    name: Retained<NSTextField>,
    members: Retained<NSTextField>,
    error: Retained<NSTextField>,
}

impl GroupsSheet {
    /// Build the sheet over the font's groups. Controls send their actions to
    /// `target`, which must respond to `groupsChosen:`, `groupsSet:` and
    /// `groupsCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, groups: &[String]) -> Self {
        let crate::form::Columns {
            label_width,
            field_x,
            field_width,
        } = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("Group:"), tr!("Name:"), tr!("Members:")],
            90.0,
        );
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
        window.setTitle(&NSString::from_str(tr!("Kerning Groups")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::GROUPS_SHEET)));

        let caption = |text: &str, y: f64| {
            crate::form::caption(mtm, text, MARGIN, y, label_width, NSTextAlignment::Right)
        };
        let field = |y: f64, id: &str, label: &str| {
            let f = NSTextField::textFieldWithString(ns_string!(""), mtm);
            f.setFrame(NSRect::new(
                NSPoint::new(field_x, y),
                NSSize::new(field_width, ROW_HEIGHT),
            ));
            f.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            f.setAccessibilityLabel(Some(&NSString::from_str(label.trim_end_matches(':'))));
            f
        };

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let group_caption = caption(tr!("Group:"), y);
        let group = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(field_x - 4.0, y - 1.0),
                NSSize::new(field_width + 4.0, 24.0),
            ),
            false,
        );
        let mut titles = vec![NSString::from_str(tr!("New group"))];
        titles.extend(groups.iter().map(|g| NSString::from_str(g)));
        group.addItemsWithTitles(&NSArray::from_retained_slice(&titles));
        group.setAccessibilityIdentifier(Some(&NSString::from_str(ids::GROUPS_GROUP)));
        group.setAccessibilityLabel(Some(&NSString::from_str(
            tr!("Group:").trim_end_matches(':'),
        )));
        // SAFETY: the action is implemented by `target`, which outlives the
        // sheet.
        unsafe {
            group.setTarget(Some(target));
            group.setAction(Some(sel!(groupsChosen:)));
        }
        y -= ROW_HEIGHT + ROW_GAP;
        let name_caption = caption(tr!("Name:"), y);
        let name = field(y, ids::GROUPS_NAME, tr!("Name:"));
        name.setPlaceholderString(Some(ns_string!("public.kern1.O")));
        y -= ROW_HEIGHT + ROW_GAP;
        let members_caption = caption(tr!("Members:"), y);
        let members = field(y, ids::GROUPS_MEMBERS, tr!("Members:"));
        members.setToolTip(Some(&NSString::from_str(tr!(
            "The glyphs of the group, separated by spaces; none deletes the group"
        ))));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 2.0),
            NSSize::new(field_width, y - ROW_GAP - buttons_top - 2.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::GROUPS_ERROR)));

        let button = |title: &str, action, id: &str, x: f64| {
            // SAFETY: the selectors are implemented by `target`, which
            // outlives the sheet.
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
                NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b
        };
        let set = button(
            tr!("Set"),
            sel!(groupsSet:),
            ids::GROUPS_SET,
            WIDTH - MARGIN - BUTTON_WIDTH,
        );
        set.setKeyEquivalent(ns_string!("\r"));
        let cancel = button(
            tr!("Cancel"),
            sel!(groupsCancel:),
            ids::GROUPS_CANCEL,
            WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0,
        );
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));

        if let Some(content) = window.contentView() {
            for view in [
                &group_caption,
                &name_caption,
                &members_caption,
                &name,
                &members,
                &error,
            ] {
                content.addSubview(view);
            }
            content.addSubview(&group);
            content.addSubview(&cancel);
            content.addSubview(&set);
        }
        window.setInitialFirstResponder(Some(&name));
        GroupsSheet {
            window,
            group,
            name,
            members,
            error,
        }
    }

    /// Choose the popup's item at `index` (0 is "New group").
    pub fn select_group(&self, index: isize) {
        self.group.selectItemAtIndex(index);
    }

    /// The group that the popup shows, or `None` for a new one.
    pub fn chosen_group(&self) -> Option<String> {
        if self.group.indexOfSelectedItem() <= 0 {
            return None;
        }
        self.group.titleOfSelectedItem().map(|t| t.to_string())
    }

    /// Show a group (or an empty new one): its name and its members.
    pub fn fill(&self, name: &str, members: &[String]) {
        self.name.setStringValue(&NSString::from_str(name));
        self.members
            .setStringValue(&NSString::from_str(&ids::group_members_text(members)));
        self.show_error("");
    }

    /// The name and the members, or the sentence that says what to fix.
    pub fn read(&self) -> Result<(String, Vec<String>), String> {
        let name = self.name.stringValue().to_string().trim().to_owned();
        if name.is_empty() {
            return Err(tr!("Name the group.").to_string());
        }
        Ok((
            name,
            ids::group_members_of(&self.members.stringValue().to_string()),
        ))
    }

    /// Show why Set was refused, in the sheet, so the person can fix it.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
