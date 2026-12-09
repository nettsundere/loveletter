//! The "Blind Reading" sheet: sheets of characters for a reader who reads
//! by eye (a person or a language model), and the score of that reader's
//! answers. These are the inputs that `loveletter font reading sheets`,
//! `font reading read` and `font reading score` take. Write Sheets writes
//! the sheets and the key, says where they are and gives the brief to pass
//! on to the reader. Read Sheets hands each sheet to the reader command
//! named, saves its answers and scores them. Score reads the answer files,
//! or the answers saved, against the key; with other reads named, it scores
//! every read together. Nothing in the font changes.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSControlStateValueOn, NSFont,
    NSPopUpButton, NSTextAlignment, NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 700.0;
const HEIGHT: f64 = 776.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 24.0;
const ROW_STEP: f64 = 32.0;
const BUTTON_WIDTH: f64 = 110.0;
const BUTTON_HEIGHT: f64 = 32.0;
const POPUP_WIDTH: f64 = 200.0;
const SMALL_WIDTH: f64 = 64.0;

/// What a Choose… button fills, by its tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// A file of characters to read.
    CharactersFile,
    /// A reference font.
    Reference,
    /// The folder that the sheets go into.
    Folder,
    /// The folder of the sheets to score.
    ScoreFolder,
    /// A second folder, for a control read.
    ControlFolder,
    /// The answers to the font's sheets.
    FontAnswers,
    /// The answers to the reference's sheets.
    ReferenceAnswers,
}

impl Choice {
    const ALL: [Choice; 7] = [
        Choice::CharactersFile,
        Choice::Reference,
        Choice::Folder,
        Choice::ScoreFolder,
        Choice::ControlFolder,
        Choice::FontAnswers,
        Choice::ReferenceAnswers,
    ];

    pub fn of_tag(tag: isize) -> Option<Choice> {
        usize::try_from(tag)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
    }

    fn tag(self) -> isize {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0) as isize
    }

    /// Whether the panel picks folders rather than files.
    pub fn folders(self) -> bool {
        matches!(
            self,
            Choice::Folder | Choice::ScoreFolder | Choice::ControlFolder
        )
    }

    /// Whether the panel picks several files or folders at once.
    pub fn several(self) -> bool {
        matches!(
            self,
            Choice::FontAnswers | Choice::ReferenceAnswers | Choice::ControlFolder
        )
    }

    /// What the panel asks for.
    pub fn message(self) -> &'static str {
        match self {
            Choice::CharactersFile => tr!("Choose a file of characters"),
            Choice::Reference => tr!(
                "Choose a reference font: a .designspace, a .ufo, or a built font (.ttf, .otf or .ttc)"
            ),
            Choice::Folder => tr!("Choose the folder for the sheets"),
            Choice::ScoreFolder | Choice::ControlFolder => {
                tr!("Choose the folder of the sheets to score.")
            }
            Choice::FontAnswers | Choice::ReferenceAnswers => tr!("Choose the answer files"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ReadingSheet {
    pub window: Retained<NSWindow>,
    what: Retained<NSPopUpButton>,
    what_value: Retained<NSTextField>,
    what_choose: Retained<NSButton>,
    beside: Retained<NSPopUpButton>,
    beside_value: Retained<NSTextField>,
    beside_choose: Retained<NSButton>,
    style: Retained<NSTextField>,
    reference_only: Retained<NSButton>,
    size: Retained<NSTextField>,
    seed: Retained<NSTextField>,
    sample: Retained<NSTextField>,
    folder: Retained<NSTextField>,
    write: Retained<NSButton>,
    written: Retained<NSTextField>,
    show_folder: Retained<NSButton>,
    brief: Retained<NSTextField>,
    reader: Retained<NSTextField>,
    read: Retained<NSButton>,
    score_folder: Retained<NSTextField>,
    control_folder: Retained<NSTextField>,
    font_answers: Retained<NSTextField>,
    reference_answers: Retained<NSTextField>,
    score: Retained<NSButton>,
    result: Retained<NSTextField>,
    status: Retained<NSTextField>,
    /// The folder that the last Write Sheets wrote, for Show Folder.
    shown: std::rc::Rc<RefCell<Option<PathBuf>>>,
}

impl ReadingSheet {
    /// Build the sheet, with `folder` (the folder that the sheets went into
    /// last time) in the folder fields and `reader` (the reader saved in the
    /// settings) in the reader field. Controls send their actions to
    /// `target`, which must respond to `readingFollow:`, `readingChoose:`,
    /// `readingWrite:`, `readingShowFolder:`, `readingRead:`,
    /// `readingScore:` and `readingClose:`.
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        folder: Option<&Path>,
        reader: Option<&str>,
    ) -> Self {
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[
                tr!("Read:"),
                tr!("Beside:"),
                tr!("Style:"),
                tr!("Size:"),
                tr!("Folder:"),
                tr!("Reader:"),
                tr!("Sheets folder:"),
                tr!("Other reads:"),
                tr!("Font's answers:"),
                tr!("Reference's answers:"),
            ],
            140.0,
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
        window.setTitle(&NSString::from_str(tr!("Blind Reading")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::READING_SHEET)));
        let content = NSView::new(mtm);
        window.setContentView(Some(&content));

        let choose_x = WIDTH - MARGIN - BUTTON_WIDTH;
        let caption = |text: &str, y: f64| {
            let c = crate::form::caption(
                mtm,
                text,
                MARGIN,
                y,
                columns.label_width,
                NSTextAlignment::Right,
            );
            content.addSubview(&c);
        };
        let field = |x: f64, y: f64, width: f64, id: &str, label: &str, tip: Option<&str>| {
            let f = NSTextField::textFieldWithString(ns_string!(""), mtm);
            f.setFrame(NSRect::new(
                NSPoint::new(x, y),
                NSSize::new(width, ROW_HEIGHT - 2.0),
            ));
            f.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            f.setAccessibilityLabel(Some(&NSString::from_str(
                label.trim_end_matches([':', '：']),
            )));
            if let Some(tip) = tip {
                f.setToolTip(Some(&NSString::from_str(tip)));
                f.setPlaceholderString(Some(&NSString::from_str(tip)));
            }
            content.addSubview(&f);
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
                NSPoint::new(x, y - 5.0),
                NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            content.addSubview(&b);
            b
        };
        let choose = |id: &str, choice: Choice, y: f64| {
            let b = button(tr!("Choose\u{2026}"), id, sel!(readingChoose:), choose_x, y);
            b.setTag(choice.tag());
            b.setToolTip(Some(&NSString::from_str(choice.message())));
            b
        };
        let popup = |items: &[&str], id: &str, label: &str, y: f64| {
            let p = NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                NSRect::new(
                    NSPoint::new(columns.field_x, y - 2.0),
                    NSSize::new(POPUP_WIDTH, ROW_HEIGHT + 4.0),
                ),
                false,
            );
            for item in items {
                p.addItemWithTitle(&NSString::from_str(item));
            }
            p.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            p.setAccessibilityLabel(Some(&NSString::from_str(
                label.trim_end_matches([':', '：']),
            )));
            // SAFETY: the target implements `readingFollow:` and outlives the sheet.
            unsafe {
                p.setTarget(Some(target));
                p.setAction(Some(sel!(readingFollow:)));
            }
            content.addSubview(&p);
            p
        };
        let value_x = columns.field_x + POPUP_WIDTH + 8.0;
        let value_width = choose_x - 8.0 - value_x;
        let wide = choose_x - 8.0 - columns.field_x;

        // What to read, and beside which reference.
        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        caption(tr!("Read:"), y);
        let what = popup(
            &ids::reading_what_items(),
            ids::READING_WHAT,
            tr!("Read:"),
            y,
        );
        let what_value = field(
            value_x,
            y,
            value_width,
            ids::READING_WHAT_VALUE,
            tr!("These characters"),
            Some(tr!("The characters to read, such as 茶菜著薄")),
        );
        let what_choose = choose(ids::READING_WHAT_CHOOSE, Choice::CharactersFile, y);
        y -= ROW_STEP;
        caption(tr!("Beside:"), y);
        let beside = popup(
            &ids::reading_beside_items(),
            ids::READING_BESIDE,
            tr!("Beside:"),
            y,
        );
        let beside_value = field(
            value_x,
            y,
            value_width,
            ids::READING_BESIDE_VALUE,
            tr!("Beside:"),
            None,
        );
        let beside_choose = choose(ids::READING_BESIDE_CHOOSE, Choice::Reference, y);
        y -= ROW_STEP;
        caption(tr!("Style:"), y);
        let style = field(
            columns.field_x,
            y,
            POPUP_WIDTH,
            ids::READING_BESIDE_STYLE,
            tr!("Style:"),
            None,
        );
        style.setToolTip(Some(&NSString::from_str(tr!(
            "The style of a loveletter font to read; empty for the style of the same name"
        ))));
        // SAFETY: the check box has no target; its state is read on Write Sheets.
        let reference_only = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Only the reference's set")),
                None,
                None,
                mtm,
            )
        };
        reference_only.setFrame(NSRect::new(
            NSPoint::new(value_x, y),
            NSSize::new(value_width, ROW_HEIGHT),
        ));
        reference_only
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::READING_REFERENCE_ONLY)));
        content.addSubview(&reference_only);
        y -= ROW_STEP;
        caption(tr!("Size:"), y);
        let size = field(
            columns.field_x,
            y,
            SMALL_WIDTH,
            ids::READING_SIZE,
            tr!("Pixels per em"),
            None,
        );
        size.setStringValue(&NSString::from_str(&ids::READING_DEFAULT_SIZE.to_string()));
        size.setToolTip(Some(&NSString::from_str(tr!("Pixels per em"))));
        let seed_caption_x = columns.field_x + SMALL_WIDTH + 24.0;
        let seed_caption = crate::form::caption(
            mtm,
            tr!("Seed:"),
            seed_caption_x,
            y,
            60.0,
            NSTextAlignment::Right,
        );
        content.addSubview(&seed_caption);
        let seed = field(
            seed_caption_x + 68.0,
            y,
            SMALL_WIDTH,
            ids::READING_SEED,
            tr!("Seed:"),
            None,
        );
        seed.setStringValue(&NSString::from_str(&ids::READING_DEFAULT_SEED.to_string()));
        let sample_caption_x = seed_caption_x + 68.0 + SMALL_WIDTH + 24.0;
        let sample_caption = crate::form::caption(
            mtm,
            tr!("Sample:"),
            sample_caption_x,
            y,
            70.0,
            NSTextAlignment::Right,
        );
        content.addSubview(&sample_caption);
        let sample = field(
            sample_caption_x + 78.0,
            y,
            SMALL_WIDTH,
            ids::READING_SAMPLE,
            tr!("Sample:"),
            None,
        );
        sample.setStringValue(&NSString::from_str(
            &ids::READING_DEFAULT_SAMPLE.to_string(),
        ));
        sample.setToolTip(Some(&NSString::from_str(tr!(
            "How many of the characters built on what the change wrote to read"
        ))));
        y -= ROW_STEP;
        caption(tr!("Folder:"), y);
        let folder_field = field(
            columns.field_x,
            y,
            wide,
            ids::READING_FOLDER,
            tr!("Folder:"),
            None,
        );
        choose(ids::READING_FOLDER_CHOOSE, Choice::Folder, y);
        y -= ROW_STEP + 4.0;
        let write = button(
            tr!("Write Sheets"),
            ids::READING_WRITE,
            sel!(readingWrite:),
            choose_x,
            y,
        );
        let show_folder = button(
            tr!("Show Folder"),
            ids::READING_SHOW_FOLDER,
            sel!(readingShowFolder:),
            choose_x - 8.0 - BUTTON_WIDTH,
            y,
        );
        show_folder.setEnabled(false);
        let label = |x: f64, y: f64, width: f64, height: f64, id: &str| {
            let l = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
            l.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
            l.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            l.setSelectable(true);
            content.addSubview(&l);
            l
        };
        let written = label(
            MARGIN,
            y - 30.0,
            choose_x - BUTTON_WIDTH - 16.0 - MARGIN,
            ROW_HEIGHT + 36.0,
            ids::READING_WRITTEN,
        );
        written.setStringValue(&NSString::from_str(tr!(
            "Write the sheets, then pass them and the brief to the reader."
        )));
        written.setTextColor(Some(&NSColor::secondaryLabelColor()));
        y -= ROW_STEP + 30.0;
        let brief_caption = crate::form::caption(
            mtm,
            tr!("Brief for the reader:"),
            MARGIN,
            y,
            WIDTH - 2.0 * MARGIN,
            NSTextAlignment::Left,
        );
        content.addSubview(&brief_caption);
        let brief_height = 64.0;
        let brief = label(
            MARGIN,
            y - brief_height - 2.0,
            WIDTH - 2.0 * MARGIN,
            brief_height,
            ids::READING_BRIEF,
        );
        brief.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        brief.setAccessibilityLabel(Some(&NSString::from_str(
            tr!("Brief for the reader:").trim_end_matches([':', '：']),
        )));
        y -= brief_height + ROW_STEP;

        // Read the sheets with a reader command, in the folder above.
        caption(tr!("Reader:"), y);
        let reader_field = field(
            columns.field_x,
            y,
            wide,
            ids::READING_READER,
            tr!("Reader:"),
            Some(tr!(
                "A command that reads one sheet: it gets the brief and the sheet's path on its input and in LOVELETTER_SHEET, and prints one line per row"
            )),
        );
        if let Some(reader) = reader {
            reader_field.setStringValue(&NSString::from_str(reader));
        }
        let read = button(
            tr!("Read Sheets"),
            ids::READING_READ,
            sel!(readingRead:),
            choose_x,
            y,
        );
        y -= ROW_STEP + 8.0;

        // Score the answers.
        let heading = crate::form::caption(
            mtm,
            tr!("Score the answers"),
            MARGIN,
            y,
            WIDTH - 2.0 * MARGIN,
            NSTextAlignment::Left,
        );
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
        content.addSubview(&heading);
        y -= ROW_STEP;
        caption(tr!("Sheets folder:"), y);
        let score_folder = field(
            columns.field_x,
            y,
            wide,
            ids::READING_SCORE_FOLDER,
            tr!("Sheets folder:"),
            None,
        );
        choose(ids::READING_SCORE_FOLDER_CHOOSE, Choice::ScoreFolder, y);
        y -= ROW_STEP;
        caption(tr!("Other reads:"), y);
        let control_folder = field(
            columns.field_x,
            y,
            wide,
            ids::READING_CONTROL_FOLDER,
            tr!("Other reads:"),
            Some(tr!(
                "Optional: the folders of other reads of the same characters, separated by semicolons"
            )),
        );
        choose(ids::READING_CONTROL_FOLDER_CHOOSE, Choice::ControlFolder, y);
        y -= ROW_STEP;
        caption(tr!("Font's answers:"), y);
        let font_answers = field(
            columns.field_x,
            y,
            wide,
            ids::READING_FONT_ANSWERS,
            tr!("Font's answers:"),
            Some(tr!("One or more answer files, separated by semicolons")),
        );
        choose(ids::READING_FONT_ANSWERS_CHOOSE, Choice::FontAnswers, y);
        y -= ROW_STEP;
        caption(tr!("Reference's answers:"), y);
        let reference_answers = field(
            columns.field_x,
            y,
            wide,
            ids::READING_REFERENCE_ANSWERS,
            tr!("Reference's answers:"),
            Some(tr!("One or more answer files, separated by semicolons")),
        );
        choose(
            ids::READING_REFERENCE_ANSWERS_CHOOSE,
            Choice::ReferenceAnswers,
            y,
        );
        y -= ROW_STEP + 4.0;
        let score = button(
            tr!("Score"),
            ids::READING_SCORE,
            sel!(readingScore:),
            choose_x,
            y,
        );

        // What the score found, then the status line and Close.
        let bottom = MARGIN + BUTTON_HEIGHT + 8.0;
        let result = label(
            MARGIN,
            bottom,
            WIDTH - 2.0 * MARGIN,
            y - 8.0 - bottom,
            ids::READING_SCORE_RESULT,
        );
        let status = NSTextField::labelWithString(ns_string!(""), mtm);
        status.setFrame(NSRect::new(
            NSPoint::new(MARGIN, MARGIN),
            NSSize::new(WIDTH - 3.0 * MARGIN - BUTTON_WIDTH, ROW_HEIGHT),
        ));
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        status.setAccessibilityIdentifier(Some(&NSString::from_str(ids::READING_STATUS)));
        content.addSubview(&status);
        let close = button(
            tr!("Close"),
            ids::READING_CLOSE,
            sel!(readingClose:),
            WIDTH - MARGIN - BUTTON_WIDTH,
            MARGIN,
        );
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        // Tab walks the controls in the order that they stand.
        window.setAutorecalculatesKeyViewLoop(true);
        window.setInitialFirstResponder(Some(&what_value));
        // Tab walks the controls in reading order. With full keyboard access
        // it reaches the pop-ups and buttons too; without a loop worked out
        // from the layout, Tab stayed on the Beside pop-up (item 142).
        window.recalculateKeyViewLoop();

        if let Some(folder) = folder {
            let shown = NSString::from_str(&folder.display().to_string());
            folder_field.setStringValue(&shown);
            score_folder.setStringValue(&shown);
        }
        let sheet = ReadingSheet {
            window,
            what,
            what_value,
            what_choose,
            beside,
            beside_value,
            beside_choose,
            style,
            reference_only,
            size,
            seed,
            sample,
            folder: folder_field,
            write,
            written,
            show_folder,
            brief,
            reader: reader_field,
            read,
            score_folder,
            control_folder,
            font_answers,
            reference_answers,
            score,
            result,
            status,
            shown: std::rc::Rc::new(RefCell::new(None)),
        };
        sheet.follow();
        sheet
    }

    /// The fields follow the popups: Choose… beside the characters serves a
    /// file; the reference's value, Choose…, style and Only the reference's
    /// set serve a reference. A change sets its own reference, the font
    /// before it, so Changes ago is off and the sample is on.
    pub fn follow(&self) {
        let what = self.what.indexOfSelectedItem().max(0) as usize;
        let change = ids::reading_what_is_change(what);
        let tip = NSString::from_str(ids::reading_what_tip(what));
        self.what_value.setPlaceholderString(Some(&tip));
        self.what_value.setToolTip(Some(&tip));
        self.what_value
            .setAccessibilityLabel(Some(&NSString::from_str(
                &self
                    .what
                    .titleOfSelectedItem()
                    .map(|t| t.to_string())
                    .unwrap_or_default(),
            )));
        self.what_choose
            .setEnabled(what == ids::READING_WHAT_FILE_ITEM);
        self.sample.setEnabled(change);
        self.beside.setAutoenablesItems(false);
        let before = ids::READING_BESIDE_BEFORE_ITEM as isize;
        if let Some(item) = self.beside.itemAtIndex(before) {
            item.setEnabled(!change);
        }
        if change && self.beside.indexOfSelectedItem() == before {
            self.beside.selectItemAtIndex(0);
        }
        let beside = self.beside.indexOfSelectedItem().max(0) as usize;
        let font = beside == ids::READING_BESIDE_FONT_ITEM;
        self.beside_value.setEnabled(beside != 0);
        self.beside_choose.setEnabled(font);
        self.style.setEnabled(font);
        self.reference_only.setEnabled(beside != 0);
        let tip = ids::reading_beside_tip(beside, change).map(NSString::from_str);
        self.beside_value.setPlaceholderString(tip.as_deref());
        self.beside_value.setToolTip(tip.as_deref());
        if beside == ids::READING_BESIDE_BEFORE_ITEM
            && self
                .beside_value
                .stringValue()
                .to_string()
                .trim()
                .parse::<usize>()
                .is_err()
        {
            self.beside_value.setStringValue(ns_string!("1"));
        }
    }

    /// What the fields hold now, for the asks that both apps share.
    fn fields(&self) -> ids::ReadingFields {
        let text = |f: &NSTextField| f.stringValue().to_string();
        ids::ReadingFields {
            what: self.what.indexOfSelectedItem().max(0) as usize,
            what_value: text(&self.what_value),
            sample: text(&self.sample),
            beside: self.beside.indexOfSelectedItem().max(0) as usize,
            beside_value: text(&self.beside_value),
            style: text(&self.style),
            reference_only: self.reference_only.state() == NSControlStateValueOn,
            size: text(&self.size),
            seed: text(&self.seed),
            folder: text(&self.folder),
            reader: text(&self.reader),
            score_folder: text(&self.score_folder),
            other_reads: text(&self.control_folder),
            font_answers: text(&self.font_answers),
            reference_answers: text(&self.reference_answers),
        }
    }

    /// What Write Sheets would ask `font reading sheets` for, or what to fix
    /// first.
    pub fn sheets_ask(&self) -> Result<loveletter_format::ReadingSheetsAsk, &'static str> {
        self.fields().sheets_ask()
    }

    /// What Score would ask `font reading score` for: the folders, the
    /// font's answers and the reference's, or what to fix first.
    #[allow(clippy::type_complexity)]
    pub fn score_ask(&self) -> Result<(Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>), &'static str> {
        self.fields().score_ask()
    }

    /// What Read Sheets would ask `font reading read` for: the folder of the
    /// sheets and the reader command, or what to fix first.
    pub fn read_ask(&self) -> Result<(PathBuf, String), &'static str> {
        self.fields().read_ask()
    }

    /// Fill the field that `choice` serves with the paths chosen.
    pub fn set_chosen(&self, choice: Choice, paths: &[PathBuf]) {
        let joined = paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("; ");
        let field = match choice {
            Choice::CharactersFile => &self.what_value,
            Choice::Reference => &self.beside_value,
            Choice::Folder => &self.folder,
            Choice::ScoreFolder => &self.score_folder,
            Choice::ControlFolder => &self.control_folder,
            Choice::FontAnswers => &self.font_answers,
            Choice::ReferenceAnswers => &self.reference_answers,
        };
        field.setStringValue(&NSString::from_str(&joined));
    }

    /// Show what Write Sheets wrote: where, the brief for the reader, and
    /// the folder to score next.
    pub fn show_written(&self, run: &loveletter_format::ReadingSheetsRun, out: &Path) {
        let sets: Vec<(&str, usize)> = run
            .sets
            .iter()
            .map(|s| (s.folder.as_str(), s.sheets.len()))
            .collect();
        let mut line = ids::reading_written_line(
            run.characters,
            &out.display().to_string(),
            &sets,
            &run.not_drawn,
            &run.no_reference,
        );
        if let Some(change) = &run.change {
            line.push('\n');
            line.push_str(&ids::reading_change_line(change));
        }
        self.written.setStringValue(&NSString::from_str(&line));
        self.written.setTextColor(Some(&NSColor::labelColor()));
        self.brief
            .setStringValue(&NSString::from_str(&run.reader_brief));
        self.score_folder
            .setStringValue(&NSString::from_str(&out.display().to_string()));
        *self.shown.borrow_mut() = Some(out.to_path_buf());
        self.show_folder.setEnabled(true);
    }

    /// The folder that the last Write Sheets wrote.
    pub fn written_folder(&self) -> Option<PathBuf> {
        self.shown.borrow().clone()
    }

    /// Show what Score found, one line each.
    pub fn show_score(&self, run: &loveletter_format::ReadingScoreRun) {
        self.result.setStringValue(&NSString::from_str(
            &ids::reading_score_lines(run).join("\n"),
        ));
    }

    /// Show what Read Sheets did and what its score found, and put the
    /// folder it read in the folder to score.
    pub fn show_read(&self, run: &loveletter_format::ReadingReadRun, folder: &Path) {
        self.result.setStringValue(&NSString::from_str(
            &ids::reading_read_lines(run).join("\n"),
        ));
        self.score_folder
            .setStringValue(&NSString::from_str(&folder.display().to_string()));
    }

    pub fn set_status(&self, text: &str) {
        self.status.setStringValue(&NSString::from_str(text));
    }

    /// While a run is under way, Write Sheets, Read Sheets and Score wait
    /// for it.
    pub fn set_busy(&self, busy: bool) {
        self.write.setEnabled(!busy);
        self.read.setEnabled(!busy);
        self.score.setEnabled(!busy);
        self.set_status(if busy { ids::reading_busy() } else { "" });
    }
}
