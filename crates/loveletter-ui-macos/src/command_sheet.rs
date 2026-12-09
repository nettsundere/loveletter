//! Font › More Commands…: the command sheet. It runs the commands that have
//! no control of their own. A menu lists them by the first sentence of
//! their description, with the CLI's name for each under it. The fields are
//! the command's arguments, as `loveletter schema` lists them, each in the
//! AppKit control for its kind (`loveletter_ui_ids::command_sheet`). The
//! reply shows under the fields as rows, tables and pictures.
//!
//! The sheet runs the `loveletter` command on the open font, as an agent
//! does. A command that changes the font saves it as one change, so Edit ›
//! Undo takes it back, and Preview runs it with `--dry-run` first.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use loveletter_format::{CommandRun, SessionPlace};
use loveletter_ui_ids as ids;
use loveletter_ui_ids::command_sheet::{
    CommandForm, Field, FieldKind, FieldValue, ReplyPart, ReplyView,
};
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSComboBox, NSControlSize,
    NSControlStateValueOn, NSFont, NSFontWeightRegular, NSGridCellPlacement, NSGridRowAlignment,
    NSGridView, NSImage, NSImageScaling, NSImageView, NSLayoutAttribute, NSMenuItem,
    NSModalResponseOK, NSOpenPanel, NSPopUpButton, NSProgressIndicator, NSProgressIndicatorStyle,
    NSSavePanel, NSScrollView, NSStackView, NSStackViewGravity, NSTableColumn, NSTableView,
    NSTableViewDataSource, NSTextField, NSTextFieldDelegate, NSUserInterfaceLayoutOrientation,
    NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSEdgeInsets, NSInteger, NSObject, NSObjectProtocol, NSPoint,
    NSRange, NSRect, NSSize, NSString, ns_string,
};

/// The width of the sheet's content, and of the text that wraps in it.
const WIDTH: f64 = 640.0;
const MARGIN: f64 = 20.0;
/// The height of the reply's scroll view.
const REPLY_HEIGHT: f64 = 240.0;
/// The tallest table of a reply, past which it scrolls.
const TABLE_HEIGHT: f64 = 180.0;

/// The rows of a table of the reply, for its `NSTableView`.
#[derive(Debug, Default)]
pub struct ReplyRowsIvars {
    rows: RefCell<Vec<Vec<String>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ReplyRows` has no Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = ReplyRowsIvars]
    #[derive(Debug)]
    pub struct ReplyRows;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for ReplyRows {}

    // SAFETY: NSTableViewDataSource has no safety requirements.
    unsafe impl NSTableViewDataSource for ReplyRows {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table: &NSTableView) -> NSInteger {
            NSInteger::try_from(self.ivars().rows.borrow().len()).unwrap_or(NSInteger::MAX)
        }

        #[unsafe(method_id(tableView:objectValueForTableColumn:row:))]
        fn object_value(
            &self,
            _table: &NSTableView,
            column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<AnyObject>> {
            self.cell(column, row)
                .map(|text| Retained::into_super(Retained::into_super(NSString::from_str(&text))))
        }
    }
);

impl ReplyRows {
    /// The text of a cell: the column's identifier is its place.
    fn cell(&self, column: Option<&NSTableColumn>, row: NSInteger) -> Option<String> {
        let column: usize = column?.identifier().to_string().parse().ok()?;
        let rows = self.ivars().rows.borrow();
        rows.get(usize::try_from(row).ok()?)?.get(column).cloned()
    }

    /// A data source for a table of `rows`, each a row of cells.
    pub(crate) fn new(mtm: MainThreadMarker, rows: Vec<Vec<String>>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ReplyRowsIvars {
            rows: RefCell::new(rows),
        });
        // SAFETY: NSObject's `init` takes no arguments and returns an initialised object.
        unsafe { msg_send![super(this), init] }
    }
}

/// The control of one field, by its kind.
#[derive(Debug)]
enum Control {
    Text(Retained<NSTextField>),
    Glyph(Retained<NSComboBox>),
    Menu(Retained<NSPopUpButton>),
    Switch(Retained<NSButton>),
}

impl Control {
    fn view(&self) -> &NSView {
        match self {
            Control::Text(c) => c,
            Control::Glyph(c) => c,
            Control::Menu(c) => c,
            Control::Switch(c) => c,
        }
    }

    fn set_enabled(&self, enabled: bool) {
        match self {
            Control::Text(c) => c.setEnabled(enabled),
            Control::Glyph(c) => c.setEnabled(enabled),
            Control::Menu(c) => c.setEnabled(enabled),
            Control::Switch(c) => c.setEnabled(enabled),
        }
    }

    fn is_enabled(&self) -> bool {
        match self {
            Control::Text(c) => c.isEnabled(),
            Control::Glyph(c) => c.isEnabled(),
            Control::Menu(c) => c.isEnabled(),
            Control::Switch(c) => c.isEnabled(),
        }
    }
}

/// A command that runs off the main thread.
#[derive(Debug)]
struct Running {
    stop: Arc<AtomicBool>,
    done: mpsc::Receiver<loveletter_font::Result<CommandRun>>,
    line: Vec<String>,
    preview: bool,
    changes_font: bool,
    /// The last progress line that the command reported.
    progress: Arc<Mutex<Option<String>>>,
}

/// The sheet and the controls that the app reads back from it.
#[derive(Debug)]
pub struct CommandSheet {
    pub window: Retained<NSWindow>,
    forms: Vec<CommandForm>,
    popup: Retained<NSPopUpButton>,
    name: Retained<NSTextField>,
    about: Retained<NSTextField>,
    fields: Retained<NSStackView>,
    controls: RefCell<Vec<Control>>,
    /// The caption beside each control, which dims with it.
    captions: RefCell<Vec<Retained<NSTextField>>>,
    /// The Choose… button beside each path field, which dims with it.
    chooses: RefCell<Vec<Option<Retained<NSButton>>>>,
    reply_scroll: Retained<NSScrollView>,
    reply: Retained<NSStackView>,
    /// The data of the reply's tables: a table does not keep its data source.
    tables: RefCell<Vec<Retained<ReplyRows>>>,
    status: Retained<NSTextField>,
    next_step: Retained<NSTextField>,
    error: Retained<NSTextField>,
    spinner: Retained<NSProgressIndicator>,
    progress: Retained<NSTextField>,
    /// The row of buttons, which the spinner and the progress line join
    /// while a command runs.
    buttons: Retained<NSStackView>,
    run: Retained<NSButton>,
    preview: Retained<NSButton>,
    close: Retained<NSButton>,
    /// The glyph that the window shows, which a glyph field starts with.
    glyph: String,
    /// Every glyph's name, which a glyph field completes from.
    glyph_names: Retained<NSArray<AnyObject>>,
    running: RefCell<Option<Running>>,
    chosen: Cell<usize>,
}

/// A label in the system font.
fn label(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    NSTextField::labelWithString(&NSString::from_str(text), mtm)
}

/// A label that wraps at the sheet's width.
fn wrapping(mtm: MainThreadMarker, text: &str, width: f64) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    label.setPreferredMaxLayoutWidth(width);
    label
}

fn identify(view: &NSView, id: &str) {
    view.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
}

fn button(
    mtm: MainThreadMarker,
    target: &AnyObject,
    title: &str,
    action: objc2::runtime::Sel,
    id: &str,
) -> Retained<NSButton> {
    // SAFETY: the target implements the action and outlives the sheet.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(target),
            Some(action),
            mtm,
        )
    };
    identify(&button, id);
    button
}

impl CommandSheet {
    /// Build the sheet on its first command. Its controls send their actions
    /// to `target`, which must respond to `commandSheetCommand:`,
    /// `commandSheetRun:`, `commandSheetPreview:`, `commandSheetClose:`,
    /// `commandSheetChoose:` and `commandSheetEdited:`. Its text fields
    /// report typing to `delegate`, which then calls
    /// [`CommandSheet::follow_fields`].
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        delegate: &ProtocolObject<dyn NSTextFieldDelegate>,
        forms: Vec<CommandForm>,
        glyph: String,
        glyph_names: &[String],
    ) -> Self {
        // SAFETY: standard initialiser; `setReleasedWhenClosed(false)` keeps
        // ownership with our Retained handle instead of AppKit.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, 300.0)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: see above.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(tr!("More Commands")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMMAND_SHEET)));

        // The command: a menu of every command that the sheet runs, each by
        // the first sentence of its description and, under it, the CLI's name.
        let popup = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(400.0, 26.0)),
            false,
        );
        if let Some(menu) = popup.menu() {
            for form in &forms {
                let item = NSMenuItem::new(mtm);
                item.setTitle(&NSString::from_str(&form.title));
                item.setSubtitle(Some(&NSString::from_str(&format!(
                    "loveletter {}",
                    form.command
                ))));
                menu.addItem(&item);
            }
        }
        identify(&popup, ids::COMMAND_SHEET_COMMAND);
        popup.setAccessibilityLabel(Some(&NSString::from_str(tr!("Command"))));
        // SAFETY: the target implements the action and outlives the sheet.
        unsafe {
            popup.setTarget(Some(target));
            popup.setAction(Some(sel!(commandSheetCommand:)));
        }
        crate::auto_layout::stretch(&popup);
        let command_caption = label(mtm, tr!("Command:"));
        let command_row = crate::auto_layout::row(mtm, &[&command_caption, &popup]);

        let name = label(mtm, "");
        name.setTextColor(Some(&NSColor::secondaryLabelColor()));
        name.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
            NSFont::smallSystemFontSize(),
            // SAFETY: a constant of AppKit's, read once.
            unsafe { NSFontWeightRegular },
        )));
        name.setSelectable(true);
        identify(&name, ids::COMMAND_SHEET_NAME);
        let about = wrapping(mtm, "", WIDTH - 2.0 * MARGIN);
        about.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        about.setTextColor(Some(&NSColor::secondaryLabelColor()));
        about.setMaximumNumberOfLines(4);
        identify(&about, ids::COMMAND_SHEET_ABOUT);

        let fields = NSStackView::new(mtm);
        fields.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        fields.setAlignment(NSLayoutAttribute::Leading);

        // The reply: rows, tables and pictures, in a scroll view that shows
        // once there is a reply.
        let reply = NSStackView::new(mtm);
        reply.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        reply.setAlignment(NSLayoutAttribute::Leading);
        reply.setSpacing(10.0);
        reply.setEdgeInsets(NSEdgeInsets {
            top: 8.0,
            left: 8.0,
            bottom: 8.0,
            right: 8.0,
        });
        reply.setTranslatesAutoresizingMaskIntoConstraints(false);
        identify(&reply, ids::COMMAND_SHEET_REPLY);
        reply.setAccessibilityLabel(Some(&NSString::from_str(tr!("Reply"))));
        let reply_scroll = NSScrollView::new(mtm);
        reply_scroll.setHasVerticalScroller(true);
        reply_scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
        reply_scroll.setDocumentView(Some(&reply));
        reply_scroll.setHidden(true);
        let clip = reply_scroll.contentView();
        crate::auto_layout::activate(&[
            reply
                .leadingAnchor()
                .constraintEqualToAnchor(&clip.leadingAnchor()),
            reply
                .trailingAnchor()
                .constraintEqualToAnchor(&clip.trailingAnchor()),
            reply.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
            reply_scroll
                .heightAnchor()
                .constraintEqualToConstant(REPLY_HEIGHT),
            reply_scroll
                .widthAnchor()
                .constraintEqualToConstant(WIDTH - 2.0 * MARGIN),
        ]);

        let status = wrapping(mtm, "", WIDTH - 2.0 * MARGIN);
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        status.setSelectable(true);
        identify(&status, ids::COMMAND_SHEET_STATUS);
        let next_step = wrapping(mtm, "", WIDTH - 2.0 * MARGIN);
        next_step.setSelectable(true);
        identify(&next_step, ids::COMMAND_SHEET_NEXT_STEP);
        let error = wrapping(mtm, "", WIDTH - 2.0 * MARGIN);
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setSelectable(true);
        identify(&error, ids::COMMAND_SHEET_ERROR);

        // While a command runs: a spinner and what runs, beside Cancel.
        let spinner = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(16.0, 16.0)),
        );
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setIndeterminate(true);
        spinner.setControlSize(NSControlSize::Small);
        // They join the row when a command starts and leave it when the
        // command answers, so their presence alone says that work runs.
        let progress = label(mtm, "");
        progress.setTextColor(Some(&NSColor::secondaryLabelColor()));
        identify(&progress, ids::COMMAND_SHEET_PROGRESS);
        crate::auto_layout::gives_way(&progress);

        // The buttons, in the order of a Mac sheet: Close, then Preview,
        // then Run, the default, at the right.
        let close = button(
            mtm,
            target,
            tr!("Close"),
            sel!(commandSheetClose:),
            ids::COMMAND_SHEET_CLOSE,
        );
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        let preview = button(
            mtm,
            target,
            tr!("Preview"),
            sel!(commandSheetPreview:),
            ids::COMMAND_SHEET_PREVIEW,
        );
        preview.setToolTip(Some(&NSString::from_str(tr!(
            "Run it without saving, to see what it would do"
        ))));
        let run = button(
            mtm,
            target,
            tr!("Run"),
            sel!(commandSheetRun:),
            ids::COMMAND_SHEET_RUN,
        );
        run.setKeyEquivalent(ns_string!("\r"));
        let buttons = crate::auto_layout::row_with_ends(mtm, &[], &[&close, &preview, &run]);
        crate::auto_layout::activate(&[buttons
            .widthAnchor()
            .constraintEqualToConstant(WIDTH - 2.0 * MARGIN)]);

        let stack = NSStackView::new(mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::Leading);
        stack.setSpacing(8.0);
        stack.setEdgeInsets(NSEdgeInsets {
            top: MARGIN,
            left: MARGIN,
            bottom: MARGIN,
            right: MARGIN,
        });
        for view in [
            &*command_row as &NSView,
            &name,
            &about,
            &fields,
            &reply_scroll,
            &status,
            &next_step,
            &error,
            &buttons,
        ] {
            stack.addArrangedSubview(view);
        }
        stack.setCustomSpacing_afterView(2.0, &command_row);
        stack.setCustomSpacing_afterView(12.0, &about);
        stack.setCustomSpacing_afterView(12.0, &fields);
        stack.setDetachesHiddenViews(true);
        window.setContentView(Some(&stack));
        // Tab moves through the controls in reading order, as they change.
        window.setAutorecalculatesKeyViewLoop(true);

        let names: Vec<Retained<AnyObject>> = glyph_names
            .iter()
            .map(|n| Retained::into_super(Retained::into_super(NSString::from_str(n))))
            .collect();
        let sheet = CommandSheet {
            window,
            forms,
            popup,
            name,
            about,
            fields,
            controls: RefCell::new(Vec::new()),
            captions: RefCell::new(Vec::new()),
            chooses: RefCell::new(Vec::new()),
            reply_scroll,
            reply,
            tables: RefCell::new(Vec::new()),
            status,
            next_step,
            error,
            spinner,
            progress,
            buttons,
            run,
            preview,
            close,
            glyph,
            glyph_names: NSArray::from_retained_slice(&names),
            running: RefCell::new(None),
            chosen: Cell::new(0),
        };
        sheet.show_command(mtm, target, delegate, 0);
        sheet
    }

    /// The form of the command chosen in the menu.
    fn form(&self) -> Option<&CommandForm> {
        self.forms.get(self.chosen.get())
    }

    /// The menu chose another command: its fields replace the last one's.
    pub fn follow_command(
        &self,
        mtm: MainThreadMarker,
        target: &AnyObject,
        delegate: &ProtocolObject<dyn NSTextFieldDelegate>,
    ) {
        let index = usize::try_from(self.popup.indexOfSelectedItem()).unwrap_or(0);
        if index != self.chosen.get() && self.running.borrow().is_none() {
            self.show_command(mtm, target, delegate, index);
        }
    }

    fn show_command(
        &self,
        mtm: MainThreadMarker,
        target: &AnyObject,
        delegate: &ProtocolObject<dyn NSTextFieldDelegate>,
        index: usize,
    ) {
        self.chosen.set(index);
        self.popup
            .selectItemAtIndex(NSInteger::try_from(index).unwrap_or(0));
        let Some(form) = self.forms.get(index).cloned() else {
            return;
        };
        self.name
            .setStringValue(&NSString::from_str(&format!("loveletter {}", form.command)));
        self.about
            .setStringValue(&NSString::from_str(&form.description));
        self.about
            .setToolTip(Some(&NSString::from_str(&form.description)));
        self.popup
            .setToolTip(Some(&NSString::from_str(&form.description)));
        for view in self.fields.arrangedSubviews().iter() {
            self.fields.removeArrangedSubview(&view);
            view.removeFromSuperview();
        }
        let grid = NSGridView::new(mtm);
        grid.setRowSpacing(8.0);
        grid.setColumnSpacing(8.0);
        grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
        let start = form.start_values(Some(&self.glyph));
        let mut controls = Vec::new();
        let mut captions = Vec::new();
        let mut chooses = Vec::new();
        for (i, field) in form.fields.iter().enumerate() {
            let control = self.control_for(mtm, target, delegate, field, start.get(i));
            let caption = label(mtm, &field.caption);
            let cell: Retained<NSView> = if field.kind.is_path() {
                let choose = button(
                    mtm,
                    target,
                    tr!("Choose\u{2026}"),
                    sel!(commandSheetChoose:),
                    &field.choose_identifier(),
                );
                choose.setTag(NSInteger::try_from(i).unwrap_or(0));
                choose.setToolTip(Some(&NSString::from_str(match field.kind {
                    FieldKind::Folder => tr!("Choose a folder"),
                    FieldKind::SavePath => tr!("Choose where to save"),
                    _ => tr!("Choose a file"),
                })));
                crate::auto_layout::stretch(control.view());
                let row = crate::auto_layout::row(mtm, &[control.view(), &choose]);
                chooses.push(Some(choose));
                Retained::into_super(row)
            } else {
                chooses.push(None);
                control.view().retain()
            };
            crate::auto_layout::width_between(&cell, 360.0, Some(460.0));
            grid.addRowWithViews(&NSArray::from_slice(&[&*caption as &NSView, &cell]));
            controls.push(control);
            captions.push(caption);
        }
        if grid.numberOfRows() > 0 {
            grid.columnAtIndex(0)
                .setXPlacement(NSGridCellPlacement::Trailing);
            self.fields.addArrangedSubview(&grid);
        }
        *self.controls.borrow_mut() = controls;
        *self.captions.borrow_mut() = captions;
        *self.chooses.borrow_mut() = chooses;
        self.follow_fields();
        self.preview.setHidden(!form.changes_font);
        self.clear_reply();
        self.show_error("");
        self.next_step.setStringValue(ns_string!(""));
        self.status.setStringValue(ns_string!(""));
        self.fit();
        // The keyboard starts in the first field, or on the menu when the
        // command takes nothing.
        let first: Retained<NSView> = match self.controls.borrow().first() {
            Some(control) => control.view().retain(),
            None => {
                let popup: &NSView = &self.popup;
                popup.retain()
            }
        };
        self.window.setInitialFirstResponder(Some(&first));
        self.window.makeFirstResponder(Some(&first));
    }

    /// The control for one field, filled with its start value.
    fn control_for(
        &self,
        mtm: MainThreadMarker,
        target: &AnyObject,
        delegate: &ProtocolObject<dyn NSTextFieldDelegate>,
        field: &Field,
        start: Option<&FieldValue>,
    ) -> Control {
        let text = match start {
            Some(FieldValue::Text(t)) => t.clone(),
            _ => String::new(),
        };
        let help = NSString::from_str(&field.help);
        let name = NSString::from_str(&field.name);
        let control = match field.kind {
            FieldKind::Flag => {
                let title = if field.help.is_empty() {
                    field.caption.trim_end_matches(':').to_owned()
                } else {
                    field.name.clone()
                };
                // A click greys out the fields that the switch rules out.
                // SAFETY: the target implements the action and outlives the sheet.
                let check = unsafe {
                    NSButton::checkboxWithTitle_target_action(
                        &NSString::from_str(&title),
                        Some(target),
                        Some(sel!(commandSheetEdited:)),
                        mtm,
                    )
                };
                Control::Switch(check)
            }
            FieldKind::Choice => {
                let menu = NSPopUpButton::initWithFrame_pullsDown(
                    NSPopUpButton::alloc(mtm),
                    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(200.0, 26.0)),
                    false,
                );
                if let Some(items) = menu.menu() {
                    for title in field.menu_items() {
                        let item = NSMenuItem::new(mtm);
                        item.setTitle(&NSString::from_str(&title));
                        items.addItem(&item);
                    }
                }
                menu.selectItemAtIndex(NSInteger::try_from(field.menu_start()).unwrap_or(0));
                menu.setAccessibilityLabel(Some(&name));
                // SAFETY: the target implements the action and outlives the sheet.
                unsafe {
                    menu.setTarget(Some(target));
                    menu.setAction(Some(sel!(commandSheetEdited:)));
                }
                Control::Menu(menu)
            }
            FieldKind::Glyph => {
                let combo = NSComboBox::new(mtm);
                // SAFETY: the array holds NSStrings, which a combo box shows as they are.
                unsafe { combo.addItemsWithObjectValues(&self.glyph_names) };
                combo.setCompletes(true);
                combo.setNumberOfVisibleItems(12);
                combo.setStringValue(&NSString::from_str(&text));
                combo.setPlaceholderString(Some(&NSString::from_str(&field.placeholder())));
                combo.setAccessibilityLabel(Some(&name));
                // SAFETY: the target implements the action and outlives the
                // sheet. The delegate implements NSTextFieldDelegate, whose
                // methods are all that a combo box sends it here, and it
                // outlives the field.
                unsafe {
                    combo.setTarget(Some(target));
                    combo.setAction(Some(sel!(commandSheetRun:)));
                    NSTextField::setDelegate(&combo, Some(delegate));
                }
                // Only Return runs the command. A field of AppKit also
                // sends its action when the focus leaves it, so Tab through
                // the sheet ran the command (the walk with Tab found the
                // sheet at work after one round, 2026-11-28).
                if let Some(cell) = combo.cell() {
                    cell.setSendsActionOnEndEditing(false);
                }
                Control::Glyph(combo)
            }
            _ => {
                let entry = NSTextField::textFieldWithString(&NSString::from_str(&text), mtm);
                entry.setPlaceholderString(Some(&NSString::from_str(&field.placeholder())));
                entry.setAccessibilityLabel(Some(&name));
                if field.kind == FieldKind::Json {
                    entry.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
                        NSFont::systemFontSize(),
                        // SAFETY: a constant of AppKit's, read once.
                        unsafe { NSFontWeightRegular },
                    )));
                }
                // Return in a field runs the command, as the default button
                // does. Typing greys out the fields that the text rules out.
                // SAFETY: the target implements the action and the delegate
                // NSTextFieldDelegate; both outlive the sheet.
                unsafe {
                    entry.setTarget(Some(target));
                    entry.setAction(Some(sel!(commandSheetRun:)));
                    entry.setDelegate(Some(delegate));
                }
                // Only Return runs the command, not leaving the field: Tab
                // from a field must never run a command.
                if let Some(cell) = entry.cell() {
                    cell.setSendsActionOnEndEditing(false);
                }
                Control::Text(entry)
            }
        };
        let view = control.view();
        identify(view, &field.identifier());
        if !field.help.is_empty() {
            view.setToolTip(Some(&help));
        }
        control
    }

    /// Grey out each field that a filled field rules out, with its caption,
    /// and put the reason first in its tooltip, which VoiceOver reads as
    /// the control's help. A field that nothing rules out any more comes
    /// back. The app calls this whenever a field changes, and on its tick.
    pub fn follow_fields(&self) {
        let Some(form) = self.form() else {
            return;
        };
        let reasons = form.ruled_out(&self.values());
        let controls = self.controls.borrow();
        let captions = self.captions.borrow();
        let chooses = self.chooses.borrow();
        for ((((field, control), caption), choose), reason) in form
            .fields
            .iter()
            .zip(controls.iter())
            .zip(captions.iter())
            .zip(chooses.iter())
            .zip(reasons)
        {
            let enabled = reason.is_none();
            let tip = match reason {
                Some(reason) if field.help.is_empty() => reason,
                Some(reason) => format!("{reason}\n{}", field.help),
                None => field.help.clone(),
            };
            let view = control.view();
            let shown = view.toolTip().map(|t| t.to_string()).unwrap_or_default();
            if control.is_enabled() == enabled && shown == tip {
                continue;
            }
            control.set_enabled(enabled);
            caption.setEnabled(enabled);
            if let Some(choose) = choose {
                choose.setEnabled(enabled);
            }
            view.setToolTip(
                (!tip.is_empty())
                    .then(|| NSString::from_str(&tip))
                    .as_deref(),
            );
        }
    }

    /// What the fields hold now, in the order of the form's fields.
    fn values(&self) -> Vec<FieldValue> {
        let form = self.form();
        self.controls
            .borrow()
            .iter()
            .enumerate()
            .map(|(i, control)| match control {
                Control::Text(c) => FieldValue::Text(c.stringValue().to_string()),
                Control::Glyph(c) => FieldValue::Text(c.stringValue().to_string()),
                Control::Switch(c) => FieldValue::On(c.state() == NSControlStateValueOn),
                Control::Menu(c) => {
                    let index = usize::try_from(c.indexOfSelectedItem()).unwrap_or(0);
                    FieldValue::Text(
                        form.and_then(|f| f.fields.get(i))
                            .map(|f| f.menu_value(index))
                            .unwrap_or_default(),
                    )
                }
            })
            .collect()
    }

    /// Choose… beside a path field: the open or the save panel fills it.
    pub fn choose_path(&self, mtm: MainThreadMarker, index: usize) {
        let Some(field) = self.form().and_then(|f| f.fields.get(index)).cloned() else {
            return;
        };
        let controls = self.controls.borrow();
        let Some(Control::Text(entry)) = controls.get(index) else {
            return;
        };
        let chosen = if field.kind == FieldKind::SavePath {
            let panel = NSSavePanel::savePanel(mtm);
            (panel.runModal() == NSModalResponseOK)
                .then(|| panel.URL().and_then(|u| u.path()))
                .flatten()
        } else {
            let panel = NSOpenPanel::openPanel(mtm);
            let folder = field.kind == FieldKind::Folder;
            panel.setCanChooseDirectories(folder);
            panel.setCanChooseFiles(!folder);
            panel.setCanCreateDirectories(folder);
            (panel.runModal() == NSModalResponseOK)
                .then(|| panel.URL().and_then(|u| u.path()))
                .flatten()
        };
        if let Some(path) = chosen {
            let path = path.to_string();
            let joined = if field.many && !entry.stringValue().to_string().trim().is_empty() {
                format!("{}; {path}", entry.stringValue())
            } else {
                path
            };
            entry.setStringValue(&NSString::from_str(&joined));
        }
        drop(controls);
        self.follow_fields();
    }

    /// Whether a command runs now.
    pub fn is_running(&self) -> bool {
        self.running.borrow().is_some()
    }

    /// Run (or Preview): run the chosen command with the fields as they are,
    /// off the main thread. A field that the command would refuse is named
    /// first, with the keyboard put in it.
    pub fn start(&self, place: SessionPlace, preview: bool) {
        if self.is_running() {
            return;
        }
        let Some(form) = self.form().cloned() else {
            return;
        };
        let line = match form.command_line(&self.values()) {
            Ok(line) => line,
            Err(problem) => {
                self.show_error(&problem.message);
                let index = form
                    .fields
                    .iter()
                    .position(|f| f.identifier() == problem.field);
                if let Some(control) =
                    index.and_then(|i| self.controls.borrow().get(i).map(|c| c.view().retain()))
                {
                    self.window.makeFirstResponder(Some(&control));
                }
                return;
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(None));
        let (tx, done) = mpsc::channel();
        {
            let line = line.clone();
            let stop = stop.clone();
            let progress = progress.clone();
            std::thread::spawn(move || {
                let ran = place.run_command(&line, preview, &stop, move |said| {
                    if let Ok(mut last) = progress.lock() {
                        *last = Some(said);
                    }
                });
                let _ = tx.send(ran);
            });
        }
        self.show_error("");
        self.next_step.setStringValue(ns_string!(""));
        self.status.setStringValue(ns_string!(""));
        self.show_working(&ids::command_sheet::running_line(&form.command));
        *self.running.borrow_mut() = Some(Running {
            stop,
            done,
            line,
            preview,
            changes_font: form.changes_font,
            progress,
        });
    }

    /// Cancel while a command runs: it stops, unless it is saving already.
    pub fn stop(&self) {
        if let Some(running) = self.running.borrow().as_ref() {
            running.stop.store(true, Ordering::Relaxed);
            self.progress
                .setStringValue(&NSString::from_str(tr!("Stopping\u{2026}")));
            self.close.setEnabled(false);
        }
    }

    /// The tick: show how far the command got, and its reply once it ends.
    /// `Some(true)` once a command that may have changed the font ended, so
    /// the app takes the change in; `Some(false)` once another one ended.
    pub fn poll(&self, mtm: MainThreadMarker) -> Option<bool> {
        let ended = {
            let guard = self.running.borrow();
            let running = guard.as_ref()?;
            if let Ok(last) = running.progress.lock()
                && let Some(line) = last.as_ref()
                && !running.stop.load(Ordering::Relaxed)
            {
                self.progress.setStringValue(&NSString::from_str(line));
            }
            match running.done.try_recv() {
                Ok(ran) => ran,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => Err(loveletter_font::Error::new(
                    loveletter_font::ErrorCode::Internal,
                    "the command stopped answering",
                )),
            }
        };
        let running = self.running.borrow_mut().take()?;
        self.show_idle();
        let command = self.form().map(|f| f.command.clone()).unwrap_or_default();
        match ended {
            Ok(CommandRun::Replied(reply)) if reply["ok"] == true => {
                self.show_reply(mtm, &ids::command_sheet::reply_view(&reply["result"]));
                self.status
                    .setStringValue(&NSString::from_str(&ids::command_sheet::ran_line(
                        &running.line,
                        running.preview,
                    )));
                Some(running.changes_font && !running.preview)
            }
            Ok(CommandRun::Replied(reply)) => {
                let (message, next_step) = ids::command_sheet::error_view(&reply["error"]);
                self.show_error(&message);
                self.next_step
                    .setStringValue(&NSString::from_str(&next_step.unwrap_or_default()));
                Some(false)
            }
            Ok(CommandRun::Stopped) => {
                self.status
                    .setStringValue(&NSString::from_str(&ids::command_sheet::stopped_line(
                        &command,
                    )));
                Some(false)
            }
            Err(e) => {
                self.show_error(&crate::app::plain_error(
                    tr!("Could not run the command"),
                    &e,
                ));
                Some(false)
            }
        }
    }

    fn show_working(&self, line: &str) {
        self.progress.setStringValue(&NSString::from_str(line));
        self.buttons
            .insertView_atIndex_inGravity(&self.spinner, 0, NSStackViewGravity::Leading);
        self.buttons
            .insertView_atIndex_inGravity(&self.progress, 1, NSStackViewGravity::Leading);
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.spinner.startAnimation(None) };
        self.run.setEnabled(false);
        self.preview.setEnabled(false);
        self.popup.setEnabled(false);
        self.close.setTitle(&NSString::from_str(tr!("Cancel")));
    }

    fn show_idle(&self) {
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.spinner.stopAnimation(None) };
        self.buttons.removeView(&self.spinner);
        self.buttons.removeView(&self.progress);
        self.run.setEnabled(true);
        self.preview.setEnabled(true);
        self.popup.setEnabled(true);
        self.close.setEnabled(true);
        self.close.setTitle(&NSString::from_str(tr!("Close")));
    }

    fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
        self.fit();
    }

    fn clear_reply(&self) {
        for view in self.reply.arrangedSubviews().iter() {
            self.reply.removeArrangedSubview(&view);
            view.removeFromSuperview();
        }
        self.tables.borrow_mut().clear();
        self.reply_scroll.setHidden(true);
    }

    /// Show a reply: its values as rows of a grid, its lists of records as
    /// tables, and its pictures with words that say what they show.
    fn show_reply(&self, mtm: MainThreadMarker, view: &ReplyView) {
        self.clear_reply();
        let mut grid: Option<Retained<NSGridView>> = None;
        let value_width = WIDTH - 2.0 * MARGIN - 220.0;
        for part in &view.parts {
            match part {
                ReplyPart::Row {
                    identifier,
                    label: caption,
                    value,
                    depth,
                } => {
                    let grid = grid.get_or_insert_with(|| self.add_grid(mtm));
                    let caption = label(mtm, &format!("{}{caption}", "\u{2003}".repeat(*depth)));
                    caption.setTextColor(Some(&NSColor::secondaryLabelColor()));
                    let shown = wrapping(mtm, value, value_width);
                    shown.setSelectable(true);
                    identify(&shown, identifier);
                    shown.setAccessibilityLabel(Some(&NSString::from_str(
                        caption.stringValue().to_string().trim(),
                    )));
                    grid.addRowWithViews(&NSArray::from_slice(&[&*caption as &NSView, &shown]));
                }
                ReplyPart::Heading {
                    label: caption,
                    depth,
                } => {
                    let grid = grid.get_or_insert_with(|| self.add_grid(mtm));
                    let heading = label(mtm, &format!("{}{caption}", "\u{2003}".repeat(*depth)));
                    heading.setFont(Some(
                        &NSFont::boldSystemFontOfSize(NSFont::systemFontSize()),
                    ));
                    let empty = NSView::new(mtm);
                    grid.addRowWithViews(&NSArray::from_slice(&[&*heading as &NSView, &empty]));
                    let row = grid.numberOfRows() - 1;
                    grid.mergeCellsInHorizontalRange_verticalRange(
                        NSRange::new(0, 2),
                        NSRange::new(usize::try_from(row).unwrap_or(0), 1),
                    );
                }
                ReplyPart::Table {
                    identifier,
                    label: caption,
                    columns,
                    rows,
                } => {
                    grid = None;
                    let heading = label(mtm, caption);
                    heading.setFont(Some(
                        &NSFont::boldSystemFontOfSize(NSFont::systemFontSize()),
                    ));
                    self.reply.addArrangedSubview(&heading);
                    let data = ReplyRows::new(mtm, rows.clone());
                    let table = NSTableView::new(mtm);
                    for (i, title) in columns.iter().enumerate() {
                        let column = NSTableColumn::initWithIdentifier(
                            NSTableColumn::alloc(mtm),
                            &NSString::from_str(&i.to_string()),
                        );
                        column.setTitle(&NSString::from_str(title));
                        column.setWidth(140.0);
                        table.addTableColumn(&column);
                    }
                    // SAFETY: the data source is kept in `tables` for as long
                    // as the table shows; a table does not retain it.
                    unsafe { table.setDataSource(Some(ProtocolObject::from_ref(&*data))) };
                    table.setUsesAlternatingRowBackgroundColors(true);
                    identify(&table, identifier);
                    table.setAccessibilityLabel(Some(&NSString::from_str(caption)));
                    table.reloadData();
                    let scroll = NSScrollView::new(mtm);
                    scroll.setHasVerticalScroller(true);
                    scroll.setHasHorizontalScroller(true);
                    scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
                    scroll.setDocumentView(Some(&table));
                    let height = (rows.len() as f64 * 20.0 + 30.0).min(TABLE_HEIGHT);
                    crate::auto_layout::activate(&[
                        scroll.heightAnchor().constraintEqualToConstant(height),
                        scroll
                            .widthAnchor()
                            .constraintEqualToConstant(WIDTH - 2.0 * MARGIN - 32.0),
                    ]);
                    self.reply.addArrangedSubview(&scroll);
                    self.tables.borrow_mut().push(data);
                }
                ReplyPart::Picture {
                    identifier,
                    label: caption,
                    path,
                    alt,
                } => {
                    grid = None;
                    let Some(image) = NSImage::initWithContentsOfFile(
                        NSImage::alloc(),
                        &NSString::from_str(path),
                    ) else {
                        continue;
                    };
                    let size = image.size();
                    let picture = NSImageView::imageViewWithImage(&image, mtm);
                    picture.setImageScaling(NSImageScaling::ScaleProportionallyDown);
                    identify(&picture, identifier);
                    picture.setAccessibilityLabel(Some(&NSString::from_str(&format!(
                        "{caption}: {alt}"
                    ))));
                    let width = size.width.clamp(1.0, WIDTH - 2.0 * MARGIN - 32.0);
                    let height = if size.width > 0.0 {
                        size.height * width / size.width
                    } else {
                        size.height
                    };
                    crate::auto_layout::activate(&[
                        picture.widthAnchor().constraintEqualToConstant(width),
                        picture
                            .heightAnchor()
                            .constraintEqualToConstant(height.min(400.0)),
                    ]);
                    self.reply.addArrangedSubview(&picture);
                }
            }
        }
        if view.left_out > 0 {
            let more = wrapping(
                mtm,
                &ids::command_sheet::left_out_line(view.left_out),
                WIDTH - 2.0 * MARGIN - 32.0,
            );
            more.setTextColor(Some(&NSColor::secondaryLabelColor()));
            self.reply.addArrangedSubview(&more);
        }
        self.reply_scroll
            .setHidden(view.parts.is_empty() && view.left_out == 0);
        self.next_step.setStringValue(&NSString::from_str(
            view.next_step.as_deref().unwrap_or_default(),
        ));
        self.fit();
    }

    fn add_grid(&self, mtm: MainThreadMarker) -> Retained<NSGridView> {
        let grid = NSGridView::new(mtm);
        grid.setRowSpacing(4.0);
        grid.setColumnSpacing(12.0);
        grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
        self.reply.addArrangedSubview(&grid);
        grid
    }

    /// The sheet takes the height that its rows need now.
    fn fit(&self) {
        if let Some(content) = self.window.contentView() {
            content.layoutSubtreeIfNeeded();
            let size = content.fittingSize();
            self.window
                .setContentSize(NSSize::new(WIDTH.max(size.width), size.height));
        }
    }
}
