//! The "Release for the Web" sheet (File › Release for the Web…). It takes
//! the inputs that `loveletter font release-web` takes: the languages as
//! check boxes, more characters, a site's pages, the folder and Slices. It
//! runs the same release off the main thread, with a progress bar and
//! Cancel, and shows the reply as a table with a row for each style. The
//! folder that it writes matches the CLI's, file for file.
//! `loveletter_ui_ids::web_release` describes what the sheet says.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use loveletter_compile::web_release::{self, LANGUAGES, Request, WebRelease};
use loveletter_font::{BackgroundTask, ErrorCode, Font, Polled};
use loveletter_format::UfoStore;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSBorderType, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSProgressIndicator, NSScrollView, NSTableColumn, NSTableView,
    NSTextAlignment, NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

use crate::command_sheet::ReplyRows;

const WIDTH: f64 = 620.0;
const HEIGHT: f64 = 590.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;
const TABLE_HEIGHT: f64 = 130.0;

/// The release running off the main thread, and what it was asked for.
type Running = BackgroundTask<loveletter_font::Result<WebRelease>>;

#[derive(Debug)]
pub struct ReleaseWebSheet {
    pub window: Retained<NSWindow>,
    languages: Vec<(&'static str, Retained<NSButton>)>,
    characters: Retained<NSTextField>,
    pages: Retained<NSTextField>,
    path: Retained<NSTextField>,
    slices: Retained<NSButton>,
    the_rest: Retained<NSTextField>,
    progress: Retained<NSProgressIndicator>,
    /// Whether the progress bar is in the sheet: only while a release runs.
    progress_shown: std::cell::Cell<bool>,
    status: Retained<NSTextField>,
    table: Retained<NSTableView>,
    rows: RefCell<Retained<ReplyRows>>,
    run: Retained<NSButton>,
    cancel: Retained<NSButton>,
    task: RefCell<Option<Running>>,
    /// Whether the status line shows why Release is off.
    hinting: std::cell::Cell<bool>,
}

impl ReleaseWebSheet {
    /// Build the sheet for `font`, proposing `proposed` as the folder.
    /// Buttons send their actions to `target`, which must respond to
    /// `releaseWebChanged:`, `chooseReleaseWebPages:`,
    /// `chooseReleaseWebPath:`, `runReleaseWeb:` and `cancelReleaseWeb:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, font: &Font, proposed: &Path) -> Self {
        let captions = [
            tr!("Languages:"),
            tr!("Characters:"),
            tr!("Pages:"),
            tr!("Folder:"),
        ];
        let crate::form::Columns {
            label_width,
            field_x,
            field_width,
        } = crate::form::Columns::fit(mtm, WIDTH, MARGIN, &captions, 80.0);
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
        window.setTitle(&NSString::from_str(tr!("Release for the Web")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RELEASE_WEB_SHEET)));
        let content = window.contentView();
        let add = |view: &objc2_app_kit::NSView| {
            if let Some(content) = &content {
                content.addSubview(view);
            }
        };

        // The languages, ticked at first where the font draws them.
        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        add(&crate::form::caption(
            mtm,
            tr!("Languages:"),
            MARGIN,
            y,
            label_width,
            NSTextAlignment::Right,
        ));
        let column = field_width / LANGUAGES.len() as f64;
        let mut languages = Vec::new();
        for (i, language) in LANGUAGES.iter().enumerate() {
            let Some((_, id)) = ids::web_release::LANGUAGE_BOXES
                .iter()
                .find(|(tag, _)| *tag == language.tag)
            else {
                continue;
            };
            // SAFETY: the target implements `releaseWebChanged:` and
            // outlives the sheet.
            let check = unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &NSString::from_str(ids::web_release::language_caption(language.tag)),
                    Some(target),
                    Some(sel!(releaseWebChanged:)),
                    mtm,
                )
            };
            check.setFrame(NSRect::new(
                NSPoint::new(field_x + column * i as f64, y),
                NSSize::new(column - 4.0, ROW_HEIGHT),
            ));
            check.setState(if web_release::covers(font, language) {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            check.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            add(&check);
            languages.push((language.tag, check));
        }

        // More characters, typed.
        y -= ROW_HEIGHT + 12.0;
        add(&crate::form::caption(
            mtm,
            tr!("Characters:"),
            MARGIN,
            y,
            label_width,
            NSTextAlignment::Right,
        ));
        let characters = NSTextField::textFieldWithString(ns_string!(""), mtm);
        characters.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        characters.setPlaceholderString(Some(&NSString::from_str(tr!(
            "More characters, such as \u{2192} \u{22ef} \u{2116}"
        ))));
        characters
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::RELEASE_WEB_CHARACTERS)));
        characters.setAccessibilityLabel(Some(&NSString::from_str(tr!("Characters to keep"))));
        // SAFETY: the target implements the action and outlives the sheet.
        unsafe {
            characters.setTarget(Some(target));
            characters.setAction(Some(sel!(releaseWebChanged:)));
        }
        add(&characters);

        // A site's pages, whose text says which characters to keep.
        y -= ROW_HEIGHT + 12.0;
        let (pages, choose_pages) = path_row(
            mtm,
            target,
            "",
            (field_x, field_width, y),
            (ids::RELEASE_WEB_PAGES, ids::RELEASE_WEB_PAGES_CHOOSE),
            sel!(chooseReleaseWebPages:),
        );
        pages.setPlaceholderString(Some(&NSString::from_str(tr!(
            "A site's folder or pages (optional)"
        ))));
        pages.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "A site's pages to read characters from"
        ))));
        add(&pages);
        add(&choose_pages);
        add(&crate::form::caption(
            mtm,
            tr!("Pages:"),
            MARGIN,
            y,
            label_width,
            NSTextAlignment::Right,
        ));

        // The folder to write into.
        y -= ROW_HEIGHT + 12.0;
        let (path, choose_path) = path_row(
            mtm,
            target,
            &proposed.display().to_string(),
            (field_x, field_width, y),
            (ids::RELEASE_WEB_PATH, ids::RELEASE_WEB_CHOOSE),
            sel!(chooseReleaseWebPath:),
        );
        path.setAccessibilityLabel(Some(&NSString::from_str(tr!("Folder"))));
        add(&path);
        add(&choose_path);
        add(&crate::form::caption(
            mtm,
            tr!("Folder:"),
            MARGIN,
            y,
            label_width,
            NSTextAlignment::Right,
        ));

        // The word for the face of the other characters, with what it gives.
        y -= ROW_HEIGHT + 12.0;
        add(&crate::form::caption(
            mtm,
            tr!("Other characters:"),
            MARGIN,
            y,
            label_width,
            NSTextAlignment::Right,
        ));
        let the_rest = NSTextField::textFieldWithString(ns_string!(""), mtm);
        the_rest.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        the_rest.setPlaceholderString(Some(&NSString::from_str(tr!(
            "A word such as rest (optional)"
        ))));
        the_rest.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RELEASE_WEB_THE_REST)));
        the_rest.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "The word for the face of the other characters"
        ))));
        add(&the_rest);
        y -= 36.0;
        let the_rest_about = secondary(
            mtm,
            ids::web_release::the_rest_about(),
            field_x,
            y,
            field_width,
        );
        the_rest_about.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, 30.0),
        ));
        add(&the_rest_about);

        // Slices, with what they give a reader.
        y -= ROW_HEIGHT + 12.0;
        // SAFETY: as for the language boxes.
        let slices = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Split Han characters into slices")),
                Some(target),
                Some(sel!(releaseWebChanged:)),
                mtm,
            )
        };
        slices.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        slices.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RELEASE_WEB_SLICES)));
        add(&slices);
        y -= 18.0;
        let slices_about = secondary(
            mtm,
            ids::web_release::slices_about(),
            field_x + 20.0,
            y,
            field_width - 20.0,
        );
        add(&slices_about);
        y -= 40.0;
        let about = secondary(mtm, ids::web_release::about(), field_x, y, field_width);
        about.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, 34.0),
        ));
        add(&about);

        // The reply: a row for each style.
        y -= TABLE_HEIGHT + 10.0;
        let rows = ReplyRows::new(mtm, Vec::new());
        let table = NSTableView::new(mtm);
        let widths = [110.0, 120.0, 140.0, 80.0, 120.0];
        for (i, title) in ids::web_release::columns().iter().enumerate() {
            let column = NSTableColumn::initWithIdentifier(
                NSTableColumn::alloc(mtm),
                &NSString::from_str(&i.to_string()),
            );
            column.setTitle(&NSString::from_str(title));
            column.setWidth(widths.get(i).copied().unwrap_or(100.0));
            table.addTableColumn(&column);
        }
        // SAFETY: the data source is kept in `rows` for as long as the table
        // shows; a table does not retain it.
        unsafe { table.setDataSource(Some(ProtocolObject::from_ref(&*rows))) };
        table.setUsesAlternatingRowBackgroundColors(true);
        table.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RELEASE_WEB_TABLE)));
        table.setAccessibilityLabel(Some(&NSString::from_str(tr!("Each style for the web"))));
        let scroll = NSScrollView::new(mtm);
        scroll.setFrame(NSRect::new(
            NSPoint::new(MARGIN, y),
            NSSize::new(WIDTH - 2.0 * MARGIN, TABLE_HEIGHT),
        ));
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(true);
        scroll.setBorderType(NSBorderType::BezelBorder);
        scroll.setDocumentView(Some(&table));
        add(&scroll);

        // What runs, what was written, or why the release refused.
        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let progress = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, y - 18.0),
                NSSize::new(WIDTH - 2.0 * MARGIN, 12.0),
            ),
        );
        progress.setIndeterminate(false);
        progress.setMinValue(0.0);
        progress.setMaxValue(1.0);
        // The bar joins the sheet only while a release runs (`set_busy`), so
        // that it leaves the accessibility tree once the release ends.
        progress.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RELEASE_WEB_PROGRESS)));
        let status = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        status.setFrame(NSRect::new(
            NSPoint::new(MARGIN, buttons_top + 6.0),
            NSSize::new(WIDTH - 2.0 * MARGIN, (y - 24.0) - (buttons_top + 6.0)),
        ));
        status.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RELEASE_WEB_STATUS)));
        add(&status);

        // SAFETY: as for the language boxes.
        let run = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Release")),
                Some(target),
                Some(sel!(runReleaseWeb:)),
                mtm,
            )
        };
        run.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        run.setKeyEquivalent(ns_string!("\r"));
        run.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RELEASE_WEB_RUN)));
        add(&run);
        // SAFETY: as for the language boxes.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(cancelReleaseWeb:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RELEASE_WEB_CANCEL)));
        add(&cancel);

        window.setAutorecalculatesKeyViewLoop(true);
        window.setInitialFirstResponder(Some(&characters));
        let sheet = ReleaseWebSheet {
            window,
            languages,
            characters,
            pages,
            path,
            slices,
            the_rest,
            progress,
            progress_shown: std::cell::Cell::new(false),
            status,
            table,
            rows: RefCell::new(rows),
            run,
            cancel,
            task: RefCell::new(None),
            hinting: std::cell::Cell::new(false),
        };
        sheet.follow_inputs();
        sheet
    }

    /// What the sheet asks for, as `font release-web` takes it.
    pub fn request(&self) -> Request {
        Request {
            languages: self
                .languages
                .iter()
                .filter(|(_, check)| check.state() == NSControlStateValueOn)
                .map(|(tag, _)| (*tag).to_owned())
                .collect(),
            characters: self.characters.stringValue().to_string(),
            characters_from: {
                let pages = self.pages.stringValue().to_string();
                let pages = pages.trim();
                if pages.is_empty() {
                    Vec::new()
                } else {
                    vec![PathBuf::from(pages)]
                }
            },
            slices: self.slices.state() == NSControlStateValueOn,
            // A word in the field asks for the rest face, as `--the-rest`
            // does; an empty field asks for none.
            the_rest: Some(self.the_rest.stringValue().to_string().trim().to_owned())
                .filter(|tag| !tag.is_empty()),
            // The source line is worked out by the release command from the
            // session's newest change.
        }
    }

    pub fn path(&self) -> PathBuf {
        PathBuf::from(self.path.stringValue().to_string().trim())
    }

    pub fn set_path(&self, path: &Path) {
        self.path
            .setStringValue(&NSString::from_str(&path.display().to_string()));
        self.follow_inputs();
    }

    pub fn set_pages(&self, path: &Path) {
        self.pages
            .setStringValue(&NSString::from_str(&path.display().to_string()));
        self.follow_inputs();
    }

    /// Whether a release runs now.
    pub fn running(&self) -> bool {
        self.task.borrow().is_some()
    }

    /// Release is offered only when the sheet asks for some character and
    /// names a folder, and no release runs; the status line says what is
    /// missing.
    pub fn follow_inputs(&self) {
        if self.running() {
            return;
        }
        let request = self.request();
        let asked = !request.languages.is_empty()
            || !request.characters.trim().is_empty()
            || !request.characters_from.is_empty();
        let folder = !self.path().as_os_str().is_empty();
        self.run.setEnabled(asked && folder);
        let hint = if !asked {
            ids::web_release::nothing_asked_line()
        } else if !folder {
            ids::web_release::no_folder_line()
        } else {
            ""
        };
        if !hint.is_empty() || self.hinting.get() {
            self.say(hint, false);
            self.hinting.set(!hint.is_empty());
        }
    }

    /// Start the release of the family that `store` holds, the open style
    /// being `font`, off the main thread.
    pub fn start(&self, store: UfoStore, font: Font) {
        if self.running() {
            return;
        }
        let request = self.request();
        let out = self.path();
        // The release keeps every core busy for minutes, so it runs on a
        // pool of its own: the window's own work never waits behind it.
        let task = BackgroundTask::start_answering(move |cancelled| {
            loveletter_font::background::apart(|| {
                web_release::release_web(&store, &font, &request, &out, cancelled)
            })
        });
        *self.task.borrow_mut() = Some(task);
        self.set_busy(true);
        self.say(ids::web_release::starting_line(), false);
    }

    /// Cancel: ask a running release to stop. It stops at its next step and
    /// writes nothing; the sheet says so once it has. Returns whether a
    /// release was running.
    pub fn stop(&self) -> bool {
        match self.task.borrow().as_ref() {
            Some(task) => {
                task.cancel();
                self.cancel.setEnabled(false);
                true
            }
            None => false,
        }
    }

    /// The tick's work: show the step that the release is on, and the reply
    /// once it is written. Returns the reply when it arrived just now.
    pub fn poll(&self) -> Option<Result<WebRelease, loveletter_font::Error>> {
        let polled = self.task.borrow().as_ref()?.poll();
        match polled {
            Polled::Running => {
                if let Some(p) =
                    loveletter_font::progress::current().filter(|p| p.what == web_release::PROGRESS)
                {
                    self.progress
                        .setDoubleValue(p.done as f64 / p.of.max(1) as f64);
                    self.say(
                        &ids::web_release::progress_line(p.done, p.of, &p.detail),
                        false,
                    );
                }
                None
            }
            Polled::Done(result) => {
                self.task.borrow_mut().take();
                self.set_busy(false);
                match &result {
                    Ok(reply) => self.show_reply(reply),
                    Err(e) if e.code == ErrorCode::Stopped => {
                        self.say(ids::web_release::stopped_line(), false)
                    }
                    Err(e) => self.say(
                        &crate::app::plain_error(
                            tr!("Could not release the family for the web"),
                            e,
                        ),
                        true,
                    ),
                }
                Some(result)
            }
            Polled::Stopped => {
                self.task.borrow_mut().take();
                self.set_busy(false);
                self.say(ids::web_release::stopped_line(), false);
                None
            }
        }
    }

    /// Fill the table with the reply, and say where the files went.
    fn show_reply(&self, reply: &WebRelease) {
        let value = serde_json::to_value(reply).unwrap_or_default();
        let rows: Vec<Vec<String>> = ids::web_release::rows(&value)
            .into_iter()
            .map(|r| r.to_vec())
            .collect();
        let data = ReplyRows::new(self.window.mtm(), rows);
        // SAFETY: the new data source is kept in `rows` while the table
        // shows it; the old one is released after the table lets it go.
        unsafe {
            self.table
                .setDataSource(Some(ProtocolObject::from_ref(&*data)))
        };
        *self.rows.borrow_mut() = data;
        self.table.reloadData();
        let summary = NSString::from_str(&ids::web_release::table_value(&value));
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { self.table.setAccessibilityValue(Some(&summary)) };
        self.say(
            &ids::web_release::done_line(reply.styles.len(), &reply.dir),
            false,
        );
        self.cancel.setTitle(&NSString::from_str(tr!("Done")));
    }

    /// While the release runs, the inputs and Release wait, the progress bar
    /// shows, and Cancel stops the release.
    fn set_busy(&self, busy: bool) {
        self.run.setEnabled(!busy);
        self.cancel.setEnabled(true);
        self.progress.setDoubleValue(0.0);
        if busy != self.progress_shown.replace(busy) {
            if busy {
                if let Some(content) = self.window.contentView() {
                    content.addSubview(&self.progress);
                }
            } else {
                self.progress.removeFromSuperview();
            }
        }
        for (_, check) in &self.languages {
            check.setEnabled(!busy);
        }
        self.characters.setEnabled(!busy);
        self.pages.setEnabled(!busy);
        self.path.setEnabled(!busy);
        self.slices.setEnabled(!busy);
        self.the_rest.setEnabled(!busy);
        if busy {
            self.cancel.setTitle(&NSString::from_str(tr!("Cancel")));
        } else {
            self.follow_inputs();
        }
    }

    /// Show `text` on the status line, in red when it is a refusal.
    fn say(&self, text: &str, error: bool) {
        self.hinting.set(false);
        let colour = if error {
            NSColor::systemRedColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        self.status.setTextColor(Some(&colour));
        self.status.setStringValue(&NSString::from_str(text));
    }
}

/// A row of a path field and its Choose… button, at `y`.
fn path_row(
    mtm: MainThreadMarker,
    target: &AnyObject,
    value: &str,
    (field_x, field_width, y): (f64, f64, f64),
    (field_id, choose_id): (&str, &str),
    choose_action: objc2::runtime::Sel,
) -> (Retained<NSTextField>, Retained<NSButton>) {
    let field = NSTextField::textFieldWithString(&NSString::from_str(value), mtm);
    field.setFrame(NSRect::new(
        NSPoint::new(field_x, y),
        NSSize::new(field_width - BUTTON_WIDTH - 8.0, ROW_HEIGHT),
    ));
    field.setAccessibilityIdentifier(Some(&NSString::from_str(field_id)));
    // SAFETY: the target implements the action and outlives the sheet.
    unsafe {
        field.setTarget(Some(target));
        field.setAction(Some(sel!(releaseWebChanged:)));
    }
    // SAFETY: the selector is implemented by `target`, which outlives the sheet.
    let choose = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(tr!("Choose\u{2026}")),
            Some(target),
            Some(choose_action),
            mtm,
        )
    };
    choose.setFrame(NSRect::new(
        NSPoint::new(field_x + field_width - BUTTON_WIDTH, y - 5.0),
        NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
    ));
    choose.setAccessibilityIdentifier(Some(&NSString::from_str(choose_id)));
    (field, choose)
}

/// A label in the secondary colour that wraps at `width`.
fn secondary(
    mtm: MainThreadMarker,
    text: &str,
    x: f64,
    y: f64,
    width: f64,
) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, 17.0)));
    label
}

/// Where the web release goes unless the person chooses otherwise: a folder
/// beside the source, named after the family (`sea-of-love-web`).
pub fn proposed_folder(root: &Path, family: &str) -> PathBuf {
    let words: Vec<String> = family
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let name = if words.is_empty() {
        "family".to_owned()
    } else {
        words.join("-")
    };
    root.join(format!("{name}-web"))
}
