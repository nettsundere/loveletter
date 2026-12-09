//! The Rebuild… sheet: the font's recorded changes, replayed onto a new
//! base, as `loveletter font rebuild` replays them. Onto names the base (a
//! template, with the font's own first, or another font). From names the
//! change to start at. Whenever either changes, the sheet works out the dry
//! run off the main thread. It lists the dry run entry by entry, with what
//! became of each. Apply writes exactly that plan as one change, and Cancel
//! leaves everything as it was.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use loveletter_font::rebuild::{self, Outcome, Rebuilt};
use loveletter_font::{BackgroundTask, Error, ErrorCode, FontStore, Polled, Session};
use loveletter_format::{SessionPlace, UfoStore};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSColor, NSControlSize, NSFont, NSMenuItem, NSPopUpButton, NSProgressIndicator,
    NSProgressIndicatorStyle, NSScrollView, NSTextAlignment, NSTextField, NSView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 460.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const INTRO_HEIGHT: f64 = 34.0;
const CHOOSE_WIDTH: f64 = 96.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;
const SPINNER: f64 = 16.0;

/// What the font is rebuilt onto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Onto {
    /// A fresh copy of a template, by name: the font itself is rebuilt.
    Template(String),
    /// Another font, at the path as typed: it receives the changes.
    Font(String),
}

/// The dry run: the planned rebuild, and the applied history that it was
/// planned from. So Apply writes it only onto the font that it was planned
/// for.
#[derive(Debug, Clone)]
pub struct Planned {
    pub onto: Onto,
    pub rebuilt: Rebuilt,
    pub seen: Vec<u64>,
}

type Key = (Onto, Option<u64>);
type Planning = BackgroundTask<loveletter_font::Result<Planned>>;
/// The applied changes as From lists them, `(id, summary)`, oldest first.
type Recipe = Vec<(u64, String)>;

/// The applied changes, read by a session of its own. Only the head of each
/// change is read, but a long history that nobody wrote to since it was
/// copied is scanned once, so the sheet reads it off the main thread and
/// fills From once the read is done.
pub fn read_recipe(place: &SessionPlace) -> loveletter_font::Result<Recipe> {
    let session = place.open()?;
    let (entries, cursor) = session.history_tail(usize::MAX)?;
    Ok(entries
        .into_iter()
        .take(cursor as usize)
        .map(|e| (e.id, e.summary))
        .collect())
}

/// The ids of the session's applied history, oldest first: what a plan is
/// made from.
pub fn applied_ids<S: FontStore>(session: &Session<S>) -> loveletter_font::Result<Vec<u64>> {
    let (entries, cursor) = session.history_tail(usize::MAX)?;
    Ok(entries.iter().take(cursor as usize).map(|e| e.id).collect())
}

/// Open another font to receive the changes, refusing the font itself, as
/// `font rebuild --onto <font>` does.
pub fn open_target(
    source: &Session<UfoStore>,
    path: &str,
) -> loveletter_font::Result<Session<UfoStore>> {
    let path = Path::new(path);
    if !path.exists() {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("no font at `{}`", path.display()),
        )
        .with_hint("Choose a .designspace, a .ufo or a folder holding one."));
    }
    let store = UfoStore::open(path)?;
    let same = |a: &Path, b: &Path| {
        a.canonicalize()
            .ok()
            .zip(b.canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
    };
    if same(store.root(), source.store().root()) {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font cannot be rebuilt onto itself",
        )
        .with_hint(format!(
            "To rebuild it on a fresh copy of its template, choose {} under Onto.",
            source.font().template
        )));
    }
    Session::open(store, source.actor())
}

/// The dry run, worked out by a session of its own on the same style.
fn plan(place: &SessionPlace, onto: Onto, from: Option<u64>) -> loveletter_font::Result<Planned> {
    let session = place.open()?;
    let source: &Session<UfoStore> = &session;
    let seen = applied_ids(source)?;
    let rebuilt = match &onto {
        Onto::Template(name) => rebuild::onto_template(source, name, from)?,
        Onto::Font(path) => {
            let target = open_target(source, path)?;
            rebuild::onto_font(source, &target, from)?
        }
    };
    Ok(Planned {
        onto,
        rebuilt,
        seen,
    })
}

/// The sheet window, its choices, and the dry run that is running or shown.
#[derive(Debug, Clone)]
pub struct RebuildSheet {
    pub window: Retained<NSWindow>,
    onto: Retained<NSPopUpButton>,
    font_path: Retained<NSTextField>,
    choose: Retained<NSButton>,
    from: Retained<NSPopUpButton>,
    summary: Retained<NSTextField>,
    spinner: Retained<NSProgressIndicator>,
    scroll: Retained<NSScrollView>,
    apply: Retained<NSButton>,
    cancel: Retained<NSButton>,
    /// For each From item after the first, the change that it starts at,
    /// once the history is read; and the read that is running.
    from_ids: Rc<RefCell<Vec<u64>>>,
    recipe: Rc<RefCell<Option<BackgroundTask<loveletter_font::Result<Recipe>>>>>,
    /// Whether Apply's write is running off the main thread. The sheet
    /// shows that, and none of its controls respond until the write is done.
    writing: Rc<Cell<bool>>,
    /// The choices that the shown plan (or the one being worked out) is for.
    asked: Rc<RefCell<Option<Key>>>,
    planning: Rc<RefCell<Option<(Key, Planning)>>>,
    planned: Rc<RefCell<Option<Planned>>>,
}

impl RebuildSheet {
    /// Build the sheet. `templates` are the template names, with the font's
    /// own first. `history` is the applied changes, oldest first, as `(id,
    /// summary)`. Controls send their actions to `target`, which must
    /// respond to `rebuildChoose:`, `rebuildChooseFont:`, `rebuildApply:`
    /// and `rebuildCancel:`.
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        templates: &[String],
        history: &[(u64, String)],
    ) -> Self {
        // The caption column is as wide as the captions in the current
        // language.
        let label_width = crate::form::caption_column(
            mtm,
            &[tr!("Font:"), tr!("From change:"), tr!("Onto:")],
            110.0,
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
        window.setTitle(&NSString::from_str(tr!("Rebuild")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REBUILD_SHEET)));

        let inner = WIDTH - 2.0 * MARGIN;
        let control_x = MARGIN + label_width + 8.0;
        let control_width = inner - label_width - 8.0;
        let caption = |title: &str, y: f64| {
            crate::form::caption(mtm, title, MARGIN, y, label_width, NSTextAlignment::Right)
        };
        let mut y = HEIGHT - MARGIN - INTRO_HEIGHT;
        let intro = NSTextField::wrappingLabelWithString(
            &NSString::from_str(tr!(
                "The font's recorded changes, made again on a new base. Nothing changes until Apply."
            )),
            mtm,
        );
        intro.setFrame(NSRect::new(
            NSPoint::new(MARGIN, y),
            NSSize::new(inner, INTRO_HEIGHT),
        ));

        // Onto: the templates, then Another font.
        y -= ROW_HEIGHT + 12.0;
        let onto_caption = caption(tr!("Onto:"), y);
        let onto = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(control_x - 3.0, y - 3.0),
                NSSize::new(control_width.min(260.0), 26.0),
            ),
            false,
        );
        for name in templates {
            onto.addItemWithTitle(&NSString::from_str(name));
        }
        if let Some(menu) = onto.menu() {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        onto.addItemWithTitle(&NSString::from_str(ids::rebuild_onto_font()));
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        unsafe {
            onto.setTarget(Some(target));
            onto.setAction(Some(sel!(rebuildChoose:)));
        }
        onto.setAccessibilityLabel(Some(&NSString::from_str(tr!("Onto"))));
        onto.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REBUILD_ONTO)));

        // The other font's path, enabled only while Onto is Another font.
        y -= ROW_HEIGHT + 10.0;
        let font_caption = caption(tr!("Font:"), y);
        let font_path = NSTextField::textFieldWithString(ns_string!(""), mtm);
        font_path.setFrame(NSRect::new(
            NSPoint::new(control_x, y),
            NSSize::new(control_width - CHOOSE_WIDTH - 8.0, ROW_HEIGHT),
        ));
        font_path.setPlaceholderString(Some(&NSString::from_str(tr!(
            "Path to a .designspace, a .ufo or a folder holding one"
        ))));
        font_path.setAccessibilityLabel(Some(&NSString::from_str(ids::rebuild_onto_font())));
        font_path.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REBUILD_ONTO_FONT)));
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let choose = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Choose\u{2026}")),
                Some(target),
                Some(sel!(rebuildChooseFont:)),
                mtm,
            )
        };
        choose.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - CHOOSE_WIDTH, y - 6.0),
            NSSize::new(CHOOSE_WIDTH, BUTTON_HEIGHT),
        ));
        choose.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REBUILD_CHOOSE_FONT)));

        // From: the first change, then each applied change.
        y -= ROW_HEIGHT + 10.0;
        let from_caption = caption(tr!("From change:"), y);
        let from = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(control_x - 3.0, y - 3.0),
                NSSize::new(control_width + 3.0, 26.0),
            ),
            false,
        );
        from.addItemWithTitle(&NSString::from_str(ids::rebuild_from_first()));
        for (id, summary) in history {
            // Two changes may have the same summary. The menu keeps one item
            // per title, so each item shows its number.
            from.addItemWithTitle(&NSString::from_str(&format!("#{id} {summary}")));
        }
        // SAFETY: as for `onto`.
        unsafe {
            from.setTarget(Some(target));
            from.setAction(Some(sel!(rebuildChoose:)));
        }
        from.setAccessibilityLabel(Some(&NSString::from_str(tr!("From change"))));
        from.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REBUILD_FROM)));

        // The dry run: its counts, then its rows.
        y -= ROW_HEIGHT + 14.0;
        let summary = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        summary.setFrame(NSRect::new(
            NSPoint::new(MARGIN, y - ROW_HEIGHT),
            NSSize::new(inner - SPINNER - 8.0, 2.0 * ROW_HEIGHT),
        ));
        summary.setSelectable(true);
        summary.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REBUILD_SUMMARY)));
        let spinner = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(mtm),
            NSRect::new(
                NSPoint::new(WIDTH - MARGIN - SPINNER, y + 3.0),
                NSSize::new(SPINNER, SPINNER),
            ),
        );
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setIndeterminate(true);
        spinner.setControlSize(NSControlSize::Small);
        spinner.setDisplayedWhenStopped(false);
        spinner.setAccessibilityLabel(Some(&NSString::from_str(ids::rebuild_working_line())));

        let list_top = y - ROW_HEIGHT - 6.0;
        let list_bottom = MARGIN + BUTTON_HEIGHT + 8.0;
        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, list_bottom),
                NSSize::new(inner, list_top - list_bottom),
            ),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        // SAFETY: the selectors are implemented by `target`, which outlives the sheet.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Apply")),
                Some(target),
                Some(sel!(rebuildApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setEnabled(false);
        apply.setToolTip(Some(&NSString::from_str(tr!(
            "Make the rebuild listed here one change; Undo takes it back"
        ))));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REBUILD_APPLY)));
        // SAFETY: as for `apply`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(rebuildCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REBUILD_CANCEL)));

        if let Some(content) = window.contentView() {
            for view in [&intro, &onto_caption, &font_caption, &from_caption] {
                content.addSubview(view);
            }
            content.addSubview(&onto);
            content.addSubview(&font_path);
            content.addSubview(&choose);
            content.addSubview(&from);
            content.addSubview(&summary);
            content.addSubview(&spinner);
            content.addSubview(&scroll);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&onto));
        let sheet = RebuildSheet {
            window,
            onto,
            font_path,
            choose,
            from,
            summary,
            spinner,
            scroll,
            apply,
            cancel,
            from_ids: Rc::new(RefCell::new(history.iter().map(|(id, _)| *id).collect())),
            recipe: Default::default(),
            writing: Default::default(),
            asked: Default::default(),
            planning: Default::default(),
            planned: Default::default(),
        };
        sheet.follow_onto();
        sheet
    }

    /// The path field and Choose… are enabled only while Onto is Another
    /// font.
    fn follow_onto(&self) {
        let other = matches!(self.choice().0, Some(Onto::Font(_)) | None);
        self.font_path.setEnabled(other);
        self.choose.setEnabled(other);
    }

    /// What the controls request now: the base (`None` while Another font
    /// has no path yet) and the change to start from.
    fn choice(&self) -> (Option<Onto>, Option<u64>) {
        let from = usize::try_from(self.from.indexOfSelectedItem())
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| self.from_ids.borrow().get(i).copied());
        let title = self
            .onto
            .titleOfSelectedItem()
            .map(|t| t.to_string())
            .unwrap_or_default();
        let onto = if title == ids::rebuild_onto_font() {
            let path = self.font_path.stringValue().to_string();
            let path = path.trim();
            (!path.is_empty()).then(|| Onto::Font(path.to_owned()))
        } else {
            Some(Onto::Template(title))
        };
        (onto, from)
    }

    /// Put a chosen font's path in the field.
    pub fn set_font_path(&self, path: &Path) {
        self.font_path
            .setStringValue(&NSString::from_str(&path.display().to_string()));
    }

    /// Runs on each tick and on every change of Onto or From. When the
    /// choices differ from those of the shown plan, work out the dry run
    /// again off the main thread, and list it once it is done.
    /// `place` gives where the font is; it is called only when a plan starts.
    pub fn follow(&self, mtm: MainThreadMarker, place: impl FnOnce() -> Option<SessionPlace>) {
        self.follow_recipe();
        self.follow_onto();
        let (onto, from) = self.choice();
        let Some(onto) = onto else {
            if self.asked.borrow_mut().take().is_some() || self.planning.borrow().is_some() {
                self.stop();
                self.show_plan(mtm, None);
                self.say(tr!("Choose the font to rebuild onto"), false);
            } else if self.summary.stringValue().to_string().is_empty() {
                self.say(tr!("Choose the font to rebuild onto"), false);
            }
            return;
        };
        let key = (onto.clone(), from);
        if self.asked.borrow().as_ref() == Some(&key) {
            self.poll(mtm);
            return;
        }
        let Some(place) = place() else {
            return;
        };
        // Only the running plan is cancelled. The history read that fills
        // From goes on. (Cancelling it here left From at "the first change"
        // for good on any font whose history took longer than the first
        // tick to read.)
        self.stop_planning();
        *self.asked.borrow_mut() = Some(key.clone());
        self.show_plan(mtm, None);
        self.say(ids::rebuild_working_line(), false);
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.spinner.startAnimation(None) };
        let task = BackgroundTask::start_apart(move |_| plan(&place, onto, from));
        *self.planning.borrow_mut() = Some((key, task));
    }

    /// Read the applied changes off the main thread. Until the read is done,
    /// From lists only the first change and waits.
    pub fn read_recipe(&self, place: SessionPlace) {
        self.from.setEnabled(false);
        *self.recipe.borrow_mut() = Some(BackgroundTask::start(move |_| read_recipe(&place)));
    }

    /// Runs on each tick: puts a finished history read into From. A history
    /// that cannot be read lists no changes to start from, and the dry run
    /// says why.
    fn follow_recipe(&self) {
        let polled = match self.recipe.borrow().as_ref() {
            Some(task) => task.poll(),
            None => return,
        };
        let recipe = match polled {
            Polled::Running => return,
            Polled::Done(recipe) => recipe.unwrap_or_default(),
            Polled::Stopped => Vec::new(),
        };
        self.recipe.borrow_mut().take();
        for (id, summary) in &recipe {
            // Two changes may have the same summary. The menu keeps one item
            // per title, so each item shows its number.
            self.from
                .addItemWithTitle(&NSString::from_str(&format!("#{id} {summary}")));
        }
        *self.from_ids.borrow_mut() = recipe.iter().map(|(id, _)| *id).collect();
        if !self.writing.get() {
            self.from.setEnabled(true);
        }
    }

    /// Work out the plan again on the next tick: the font has changed since.
    pub fn plan_again(&self) {
        *self.asked.borrow_mut() = None;
    }

    /// Cancel the running dry run: another plan was requested, the sheet
    /// closes, or the app quits.
    fn stop_planning(&self) {
        if let Some((_, task)) = self.planning.borrow_mut().take() {
            task.cancel();
        }
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.spinner.stopAnimation(None) };
    }

    /// Cancel everything that is running, the history read too: the sheet
    /// closes or the app quits.
    pub fn stop(&self) {
        self.stop_planning();
        if let Some(task) = self.recipe.borrow_mut().take() {
            task.cancel();
        }
    }

    /// Take a finished dry run, if it is for the choices shown.
    fn poll(&self, mtm: MainThreadMarker) {
        let polled = match self.planning.borrow().as_ref() {
            Some((_, task)) => task.poll(),
            None => return,
        };
        let result = match polled {
            Polled::Running => {
                // The replay reports which change it is on, out of how many.
                if let Some(p) = loveletter_font::progress::current() {
                    self.say(&ids::rebuild_progress_line(p.done, p.of), false);
                }
                return;
            }
            Polled::Done(result) => Some(result),
            Polled::Stopped => None,
        };
        let Some((key, _)) = self.planning.borrow_mut().take() else {
            return;
        };
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.spinner.stopAnimation(None) };
        if self.asked.borrow().as_ref() != Some(&key) {
            return;
        }
        match result {
            Some(Ok(planned)) => {
                let r = &planned.rebuilt;
                self.say(
                    &ids::rebuild_counts_line(r.applied.len(), r.changed.len(), r.skipped.len()),
                    false,
                );
                self.show_plan(mtm, Some(planned));
            }
            Some(Err(e)) => self.say(
                &crate::app::plain_error(tr!("Could not rebuild the font"), &e),
                true,
            ),
            None => self.say(tr!("Could not rebuild the font"), true),
        }
    }

    /// The plan's rows, one line each, with Apply enabled while the plan
    /// changes something.
    fn show_plan(&self, mtm: MainThreadMarker, planned: Option<Planned>) {
        let width = self.scroll.contentSize().width;
        let rows: Vec<(String, String)> = planned
            .as_ref()
            .map(|p| {
                p.rebuilt
                    .rows()
                    .into_iter()
                    .map(|(outcome, e)| {
                        let outcome = match outcome {
                            Outcome::Applied => "applied",
                            Outcome::Changed => "changed",
                            Outcome::Skipped => "skipped",
                        };
                        let parts: Vec<String> = e
                            .parts_skipped
                            .iter()
                            .map(|s| match &s.glyph {
                                Some(g) => format!("{} {g}: {}", s.op, s.reason),
                                None => format!("{}: {}", s.op, s.reason),
                            })
                            .collect();
                        (
                            ids::rebuild_row_line(e.id, &e.summary, outcome, e.how.as_deref()),
                            parts.join("\n"),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let height = (rows.len() as f64 * ROW_HEIGHT).max(self.scroll.contentSize().height);
        let list = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
        );
        list.setAccessibilityElement(true);
        // SAFETY: constant role string exported by AppKit.
        list.setAccessibilityRole(Some(unsafe { NSAccessibilityListRole }));
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REBUILD_ROWS)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("Rebuild"))));
        let lines: Vec<&str> = rows.iter().map(|(line, _)| line.as_str()).collect();
        let value = NSString::from_str(&lines.join("\n"));
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { list.setAccessibilityValue(Some(&value)) };
        for (i, (line, parts)) in rows.iter().enumerate() {
            let row = NSTextField::labelWithString(&NSString::from_str(line), mtm);
            row.setFrame(NSRect::new(
                NSPoint::new(6.0, height - (i as f64 + 1.0) * ROW_HEIGHT),
                NSSize::new(width - 12.0, ROW_HEIGHT - 2.0),
            ));
            row.setFont(Some(&NSFont::systemFontOfSize(12.0)));
            row.setSelectable(true);
            if !parts.is_empty() {
                row.setToolTip(Some(&NSString::from_str(parts)));
            }
            row.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::rebuild_row(i))));
            list.addSubview(&row);
        }
        self.scroll.setDocumentView(Some(&list));
        let changes = planned.as_ref().is_some_and(|p| p.rebuilt.op.is_some());
        self.apply.setEnabled(changes);
        // For a plan that changes nothing, the tooltip of the greyed-out
        // Apply says so.
        let nothing = planned.is_some() && !changes;
        let tip = if nothing {
            tr!("The font already stands as the rebuild would leave it: nothing to change.")
        } else {
            tr!("Make the rebuild listed here one change; Undo takes it back")
        };
        self.apply.setToolTip(Some(&NSString::from_str(tip)));
        self.summary
            .setToolTip(nothing.then(|| NSString::from_str(tip)).as_deref());
        *self.planned.borrow_mut() = planned;
    }

    /// The plan shown, ready to write.
    pub fn planned(&self) -> Option<Planned> {
        self.planned.borrow().clone()
    }

    /// The summary line: counts, progress, or why there is no plan.
    pub fn say(&self, text: &str, error: bool) {
        self.summary.setStringValue(&NSString::from_str(text));
        let colour = if error {
            NSColor::systemRedColor()
        } else {
            NSColor::labelColor()
        };
        self.summary.setTextColor(Some(&colour));
    }

    /// Show why Apply did not work; the plan stays listed.
    pub fn show_error(&self, text: &str) {
        self.say(text, true);
    }

    /// Apply's write is running. The sheet shows that, and Apply and Cancel
    /// turn grey, since a write cannot be cancelled halfway.
    pub fn show_writing(&self) {
        self.writing.set(true);
        self.say(&ids::writing_font_line(), false);
        self.apply.setEnabled(false);
        self.cancel.setEnabled(false);
        self.onto.setEnabled(false);
        self.from.setEnabled(false);
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.spinner.startAnimation(None) };
    }

    /// Apply's write is over (done, or refused): the sheet responds again.
    pub fn show_written(&self) {
        self.writing.set(false);
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.spinner.stopAnimation(None) };
        self.cancel.setEnabled(true);
        self.onto.setEnabled(true);
        self.from.setEnabled(self.recipe.borrow().is_none());
        self.apply.setEnabled(
            self.planned
                .borrow()
                .as_ref()
                .is_some_and(|p| p.rebuilt.op.is_some()),
        );
    }

    /// Whether Apply's write is running.
    pub fn writing(&self) -> bool {
        self.writing.get()
    }
}

/// The templates as the Onto popup lists them, with the font's own first.
pub fn templates_for(own: &str) -> Vec<String> {
    let mut names: Vec<String> = loveletter_font::template::summaries()
        .map(|s| s.into_iter().map(|t| t.name).collect())
        .unwrap_or_default();
    if let Some(i) = names.iter().position(|n| n == own) {
        let name = names.remove(i);
        names.insert(0, name);
    }
    names
}
