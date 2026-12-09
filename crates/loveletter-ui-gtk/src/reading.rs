//! The "Blind Reading" dialog: sheets of characters for a reader who reads
//! by eye (a person or a language model), and the score of that reader's
//! answers. These are the inputs that `loveletter font reading sheets`,
//! `font reading read` and `font reading score` take. Write Sheets writes
//! the sheets and the key, says where they are and gives the brief to pass
//! on to the reader. Read Sheets hands each sheet to the reader command
//! named, saves its answers and scores them. Score reads the answer files,
//! or the answers saved, against the key; with other reads named, it scores
//! every read together. Nothing in the font changes.
//!
//! The dialog follows the GNOME HIG: its fields are libadwaita rows in
//! groups, each Choose… sits at the end of the row that it fills, and the
//! work under way shows beside the status line at the bottom.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::app::Shell;
use crate::identifier::{identify, identify_named, identify_row};

/// A caption without its colon, as the title of a row.
fn title(caption: &str) -> &str {
    caption.trim_end_matches([':', '：'])
}

/// The label that shows `row`'s title, which libadwaita keeps inside the
/// row. As the mnemonic label of the row's drop-down, it names the
/// drop-down for a screen reader, as a caption beside a field does.
fn title_label(row: &adw::ActionRow) -> Option<gtk::Label> {
    let shown = row.title();
    let mut stack = vec![row.clone().upcast::<gtk::Widget>()];
    while let Some(widget) = stack.pop() {
        if let Some(label) = widget.downcast_ref::<gtk::Label>()
            && label.label() == shown
        {
            return Some(label.clone());
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            stack.push(c);
        }
    }
    None
}

/// The place of the item that a drop-down shows (0 when it shows none).
fn chosen(menu: &gtk::DropDown) -> usize {
    match menu.selected() {
        gtk::INVALID_LIST_POSITION => 0,
        n => n as usize,
    }
}

/// The dialog's controls while it is up; the shell fills them in when a run
/// ends.
#[derive(Debug)]
pub struct ReadingView {
    what: gtk::DropDown,
    what_value: adw::EntryRow,
    what_choose: gtk::Button,
    sample: adw::EntryRow,
    beside: gtk::DropDown,
    /// Leaves Changes ago out of the Beside menu while the Read menu names
    /// a change, which sets its own reference. `beside_change` says whether
    /// it does now.
    beside_filter: gtk::CustomFilter,
    beside_change: Rc<Cell<bool>>,
    beside_value: adw::EntryRow,
    beside_choose: gtk::Button,
    style: adw::EntryRow,
    reference_only: adw::SwitchRow,
    size: adw::EntryRow,
    seed: adw::EntryRow,
    folder: adw::EntryRow,
    write: gtk::Button,
    written: gtk::Label,
    show_folder: gtk::Button,
    brief: gtk::Label,
    reader: adw::EntryRow,
    read: gtk::Button,
    score_folder: adw::EntryRow,
    other_reads: adw::EntryRow,
    font_answers: adw::EntryRow,
    reference_answers: adw::EntryRow,
    score: gtk::Button,
    result: gtk::Label,
    /// Turns while Write Sheets or Score runs.
    spinner: gtk::Spinner,
    /// Fills while Read Sheets runs, as the sheets get their answers.
    progress: gtk::ProgressBar,
    status: gtk::Label,
    /// The folder that the last Write Sheets wrote, for Show Folder.
    shown: RefCell<Option<PathBuf>>,
}

impl ReadingView {
    /// The fields follow the drop-downs: Choose… beside the characters
    /// serves a file; the reference's value, Choose…, style and Only the
    /// reference's set serve a reference. A change sets its own reference,
    /// the font before it, so Changes ago leaves the Beside menu and the
    /// sample is on.
    fn follow(&self) {
        let what = chosen(&self.what);
        let change = ids::reading_what_is_change(what);
        // The row's title says what to type, as a placeholder would; a
        // screen reader names the field by the item chosen, as on macOS.
        let tip = ids::reading_what_tip(what);
        self.what_value.set_title(tip);
        self.what_value.set_tooltip_text(Some(tip));
        if let Some(item) = ids::reading_what_items().get(what) {
            self.what_value
                .upcast_ref::<gtk::Widget>()
                .update_property(&[Property::Label(item)]);
        }
        self.what_choose
            .set_sensitive(what == ids::READING_WHAT_FILE_ITEM);
        self.sample.set_sensitive(change);
        if change != self.beside_change.get() {
            // Noted first: leaving Changes ago calls this again.
            self.beside_change.set(change);
            if change && chosen(&self.beside) == ids::READING_BESIDE_BEFORE_ITEM {
                self.beside.set_selected(0);
            }
            self.beside_filter.changed(if change {
                gtk::FilterChange::MoreStrict
            } else {
                gtk::FilterChange::LessStrict
            });
        }
        let beside = chosen(&self.beside);
        let font = beside == ids::READING_BESIDE_FONT_ITEM;
        self.beside_value.set_sensitive(beside != 0);
        self.beside_choose.set_sensitive(font);
        self.style.set_sensitive(font);
        self.reference_only.set_sensitive(beside != 0);
        let tip = ids::reading_beside_tip(beside, change);
        self.beside_value.set_title(
            tip.or_else(|| ids::reading_beside_items().get(beside).copied())
                .unwrap_or_default(),
        );
        self.beside_value.set_tooltip_text(tip);
        if beside == ids::READING_BESIDE_BEFORE_ITEM
            && self.beside_value.text().trim().parse::<usize>().is_err()
        {
            self.beside_value.set_text("1");
        }
    }

    /// What the fields hold now, for the asks that both apps share.
    fn fields(&self) -> ids::ReadingFields {
        ids::ReadingFields {
            what: chosen(&self.what),
            what_value: self.what_value.text().into(),
            sample: self.sample.text().into(),
            beside: chosen(&self.beside),
            beside_value: self.beside_value.text().into(),
            style: self.style.text().into(),
            reference_only: self.reference_only.is_active(),
            size: self.size.text().into(),
            seed: self.seed.text().into(),
            folder: self.folder.text().into(),
            reader: self.reader.text().into(),
            score_folder: self.score_folder.text().into(),
            other_reads: self.other_reads.text().into(),
            font_answers: self.font_answers.text().into(),
            reference_answers: self.reference_answers.text().into(),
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

    /// Show what Write Sheets wrote: where, what a change wrote, the brief
    /// for the reader, and the folder to score next.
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
        self.written.set_label(&line);
        self.written.remove_css_class("dim-label");
        self.written.set_selectable(true);
        self.brief.set_label(&run.reader_brief);
        self.brief.set_selectable(!run.reader_brief.is_empty());
        self.announce(&line);
        self.score_folder.set_text(&out.display().to_string());
        *self.shown.borrow_mut() = Some(out.to_path_buf());
        self.show_folder.set_sensitive(true);
    }

    /// Show what Score found, one line each.
    pub fn show_score(&self, run: &loveletter_format::ReadingScoreRun) {
        self.show_result(&ids::reading_score_lines(run));
    }

    /// Show what Read Sheets did and what its score found, and put the
    /// folder that it read in the folder to score.
    pub fn show_read(&self, run: &loveletter_format::ReadingReadRun, folder: &Path) {
        self.show_result(&ids::reading_read_lines(run));
        self.score_folder.set_text(&folder.display().to_string());
    }

    /// Fill the result, one line each, and read its first line out.
    fn show_result(&self, lines: &[String]) {
        self.result.set_label(&lines.join("\n"));
        self.result.set_selectable(!lines.is_empty());
        if let Some(first) = lines.first() {
            self.announce(first);
        }
    }

    /// Say `text` to a screen reader, which reads no change of a label by
    /// itself.
    fn announce(&self, text: &str) {
        self.status
            .announce(text, gtk::AccessibleAnnouncementPriority::Medium);
    }

    /// What the dialog is doing, or why it cannot; a screen reader hears it.
    pub fn set_status(&self, text: &str) {
        self.status.set_label(text);
        if !text.is_empty() {
            self.announce(text);
        }
    }

    /// While a run is under way, Write Sheets, Read Sheets and Score wait
    /// for it, and the spinner turns. When it ends, the bar of a read goes
    /// too.
    pub fn set_busy(&self, busy: bool) {
        self.write.set_sensitive(!busy);
        self.read.set_sensitive(!busy);
        self.score.set_sensitive(!busy);
        self.spinner.set_visible(busy);
        self.spinner.set_spinning(busy);
        if !busy {
            self.progress.set_visible(false);
        }
        self.set_status(if busy { ids::reading_busy() } else { "" });
    }

    /// While Read Sheets runs: `done` of the `of` sheets have answers. The
    /// bar takes the spinner's place, since it can say how far the read got.
    pub fn show_reading(&self, done: usize, of: usize) {
        let line = ids::reading_read_progress(done, of);
        self.spinner.set_visible(false);
        self.spinner.set_spinning(false);
        self.progress.set_visible(true);
        self.progress.set_fraction(if of == 0 {
            0.0
        } else {
            (done as f64 / of as f64).clamp(0.0, 1.0)
        });
        if self.status.label() != line {
            self.progress.update_property(&[Property::Label(&line)]);
            self.set_status(&line);
        }
    }
}

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    if shell.reading_open() {
        return;
    }
    // A field is a row titled by its caption; a screen reader names it by
    // the caption too. A hint goes into the tooltip.
    let entry = |caption: &str, id: &str, tip: Option<&str>| {
        let row = adw::EntryRow::builder().title(title(caption)).build();
        if let Some(tip) = tip {
            row.set_tooltip_text(Some(tip));
        }
        // libadwaita labels the row by both of its title labels: the one
        // shown while the row is empty and the one above the text. So the
        // row's name said its title twice ("Size Size"). The row takes the
        // caption alone.
        row.upcast_ref::<gtk::Widget>()
            .reset_relation(gtk::AccessibleRelation::LabelledBy);
        identify_named(&row, id, caption);
        row
    };
    let button = |label: &str, id: &str| {
        let b = gtk::Button::with_label(label);
        identify(&b, id);
        b
    };
    // Choose… sits at the end of the row that it fills; its tooltip says
    // what it asks for.
    let choose = |row: &adw::EntryRow, id: &str, asks: &str| {
        let b = gtk::Button::builder()
            .label(tr!("Choose\u{2026}"))
            .valign(gtk::Align::Center)
            .tooltip_text(asks)
            .css_classes(vec!["flat"])
            .build();
        identify(&b, id);
        row.add_suffix(&b);
        b
    };
    // A menu is a drop-down at the end of a row titled by its caption. The
    // drop-down is the one stop for the keyboard, and a screen reader names
    // it by the caption, then reads the item that it shows.
    let menu_row = |caption: &str, menu: &gtk::DropDown| {
        let row = adw::ActionRow::builder()
            .title(title(caption))
            .focusable(false)
            .build();
        menu.set_valign(gtk::Align::Center);
        row.add_suffix(menu);
        if let Some(label) = title_label(&row) {
            label.set_mnemonic_widget(Some(menu));
        }
        row
    };
    let strings = |model: &gtk::gio::ListModel, id: &str| {
        let menu = gtk::DropDown::new(
            Some(model.clone()),
            Some(gtk::PropertyExpression::new(
                gtk::StringObject::static_type(),
                None::<gtk::Expression>,
                "string",
            )),
        );
        identify(&menu, id);
        menu
    };

    // What to read.
    let what_items = gtk::StringList::new(&ids::reading_what_items());
    let what = strings(what_items.upcast_ref(), ids::READING_WHAT);
    let what_value = entry(tr!("Read:"), ids::READING_WHAT_VALUE, None);
    let what_choose = choose(
        &what_value,
        ids::READING_WHAT_CHOOSE,
        tr!("Choose a file of characters"),
    );
    let sample = entry(
        tr!("Sample:"),
        ids::READING_SAMPLE,
        Some(tr!(
            "How many of the characters built on what the change wrote to read"
        )),
    );
    sample.set_input_purpose(gtk::InputPurpose::Digits);
    sample.set_text(&ids::READING_DEFAULT_SAMPLE.to_string());
    let what_group = adw::PreferencesGroup::new();
    what_group.add(&menu_row(tr!("Read:"), &what));
    what_group.add(&what_value);
    what_group.add(&sample);

    // The reference. Changes ago leaves the menu while a change is read.
    let beside_items = gtk::StringList::new(&ids::reading_beside_items());
    let before_item = beside_items.item(ids::READING_BESIDE_BEFORE_ITEM as u32);
    let beside_change = Rc::new(Cell::new(false));
    let beside_filter = {
        let change = beside_change.clone();
        gtk::CustomFilter::new(move |item| !(change.get() && before_item.as_ref() == Some(item)))
    };
    let beside_model = gtk::FilterListModel::new(Some(beside_items), Some(beside_filter.clone()));
    let beside = strings(beside_model.upcast_ref(), ids::READING_BESIDE);
    let beside_value = entry(tr!("Beside:"), ids::READING_BESIDE_VALUE, None);
    let beside_choose = choose(
        &beside_value,
        ids::READING_BESIDE_CHOOSE,
        tr!(
            "Choose a reference font: a .designspace, a .ufo, or a built font (.ttf, .otf or .ttc)"
        ),
    );
    let style = entry(
        tr!("Style:"),
        ids::READING_BESIDE_STYLE,
        Some(tr!(
            "The style of a loveletter font to read; empty for the style of the same name"
        )),
    );
    let reference_only = adw::SwitchRow::builder()
        .title(tr!("Only the reference's set"))
        .build();
    identify_row(
        &reference_only,
        ids::READING_REFERENCE_ONLY,
        tr!("Only the reference's set"),
        tr!(
            "Write only the reference font's set, without this font's, so that these answers can be scored against it later"
        ),
    );
    let beside_group = adw::PreferencesGroup::new();
    beside_group.add(&menu_row(tr!("Beside:"), &beside));
    beside_group.add(&beside_value);
    beside_group.add(&style);
    beside_group.add(&reference_only);

    // How to draw the sheets, and where they go.
    let size = entry(tr!("Size:"), ids::READING_SIZE, Some(tr!("Pixels per em")));
    size.set_input_purpose(gtk::InputPurpose::Number);
    size.set_text(&ids::READING_DEFAULT_SIZE.to_string());
    let seed = entry(tr!("Seed:"), ids::READING_SEED, None);
    seed.set_input_purpose(gtk::InputPurpose::Digits);
    seed.set_text(&ids::READING_DEFAULT_SEED.to_string());
    let folder = entry(tr!("Folder:"), ids::READING_FOLDER, None);
    let folder_choose = choose(
        &folder,
        ids::READING_FOLDER_CHOOSE,
        tr!("Choose the folder for the sheets"),
    );
    let sheets_group = adw::PreferencesGroup::new();
    sheets_group.add(&size);
    sheets_group.add(&seed);
    sheets_group.add(&folder);

    // Selectable, so that a path or a line can be copied, once it holds
    // one: an empty or a hint label would be a silent stop for the keyboard.
    let label = |id: &str, text: &str| {
        let l = gtk::Label::builder()
            .label(text)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .hexpand(true)
            .build();
        identify(&l, id);
        l
    };
    let written = label(
        ids::READING_WRITTEN,
        tr!("Write the sheets, then pass them and the brief to the reader."),
    );
    written.add_css_class("dim-label");
    let show_folder = button(tr!("Show Folder"), ids::READING_SHOW_FOLDER);
    show_folder.set_sensitive(false);
    show_folder.set_valign(gtk::Align::Start);
    let write = button(tr!("Write Sheets"), ids::READING_WRITE);
    write.add_css_class("suggested-action");
    write.set_valign(gtk::Align::Start);
    // The GNOME order: the action on the right.
    let write_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .build();
    write_row.append(&written);
    write_row.append(&show_folder);
    write_row.append(&write);

    let brief_heading = gtk::Label::builder()
        .label(title(tr!("Brief for the reader:")))
        .xalign(0.0)
        .css_classes(vec!["heading"])
        .accessible_role(gtk::AccessibleRole::Heading)
        .build();
    let brief = label(ids::READING_BRIEF, "");
    brief.add_css_class("caption");
    let brief_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .build();
    brief_box.append(&brief_heading);
    brief_box.append(&brief);

    // Read the sheets with a reader command, in the folder above.
    let reader = entry(
        tr!("Reader:"),
        ids::READING_READER,
        Some(tr!(
            "A command that reads one sheet: it gets the brief and the sheet's path on its input and in LOVELETTER_SHEET, and prints one line per row"
        )),
    );
    if let Some(saved) = loveletter_font::Settings::load().reader {
        reader.set_text(&saved);
    }
    let read = button(tr!("Read Sheets"), ids::READING_READ);
    read.set_halign(gtk::Align::End);
    let read_group = adw::PreferencesGroup::new();
    read_group.add(&reader);

    // Score the answers.
    let score_folder = entry(tr!("Sheets folder:"), ids::READING_SCORE_FOLDER, None);
    let score_folder_choose = choose(
        &score_folder,
        ids::READING_SCORE_FOLDER_CHOOSE,
        tr!("Choose the folder of the sheets to score."),
    );
    let other_reads = entry(
        tr!("Other reads:"),
        ids::READING_CONTROL_FOLDER,
        Some(tr!(
            "Optional: the folders of other reads of the same characters, separated by semicolons"
        )),
    );
    let other_reads_choose = choose(
        &other_reads,
        ids::READING_CONTROL_FOLDER_CHOOSE,
        tr!("Choose the folder of the sheets to score."),
    );
    let font_answers = entry(
        tr!("Font's answers:"),
        ids::READING_FONT_ANSWERS,
        Some(tr!("One or more answer files, separated by semicolons")),
    );
    let font_answers_choose = choose(
        &font_answers,
        ids::READING_FONT_ANSWERS_CHOOSE,
        tr!("Choose the answer files"),
    );
    let reference_answers = entry(
        tr!("Reference's answers:"),
        ids::READING_REFERENCE_ANSWERS,
        Some(tr!("One or more answer files, separated by semicolons")),
    );
    let reference_answers_choose = choose(
        &reference_answers,
        ids::READING_REFERENCE_ANSWERS_CHOOSE,
        tr!("Choose the answer files"),
    );
    let score_group = adw::PreferencesGroup::builder()
        .title(tr!("Score the answers"))
        .build();
    score_group.add(&score_folder);
    score_group.add(&other_reads);
    score_group.add(&font_answers);
    score_group.add(&reference_answers);
    let score = button(tr!("Score"), ids::READING_SCORE);
    score.add_css_class("suggested-action");
    score.set_halign(gtk::Align::End);
    let result = label(ids::READING_SCORE_RESULT, "");

    // The bottom bar: the work under way, what the dialog is doing or why
    // it cannot, and Close.
    let spinner = gtk::Spinner::builder()
        .visible(false)
        .accessible_role(gtk::AccessibleRole::ProgressBar)
        .tooltip_text(ids::reading_busy())
        .build();
    spinner.update_property(&[Property::Label(ids::reading_busy())]);
    let progress = gtk::ProgressBar::builder()
        .visible(false)
        .valign(gtk::Align::Center)
        .width_request(120)
        .build();
    let status = gtk::Label::builder()
        .label("")
        .xalign(0.0)
        .hexpand(true)
        .wrap(true)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&status, ids::READING_STATUS);
    let close = button(tr!("Close"), ids::READING_CLOSE);
    close.set_valign(gtk::Align::Center);

    if let Some(last) = shell.reading_folder() {
        folder.set_text(&last.display().to_string());
        score_folder.set_text(&last.display().to_string());
    }

    let page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_start(12)
        .margin_end(12)
        .margin_top(12)
        .margin_bottom(24)
        .build();
    page.append(&what_group);
    page.append(&beside_group);
    page.append(&sheets_group);
    page.append(&write_row);
    page.append(&brief_box);
    page.append(&read_group);
    page.append(&read);
    page.append(&score_group);
    page.append(&score);
    page.append(&result);
    let clamp = adw::Clamp::builder().maximum_size(720).child(&page).build();
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&clamp)
        .vexpand(true)
        .propagate_natural_height(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    let bottom = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .margin_start(12)
        .margin_end(12)
        .margin_top(6)
        .margin_bottom(12)
        .build();
    bottom.append(&spinner);
    bottom.append(&progress);
    bottom.append(&status);
    bottom.append(&close);

    let dialog = adw::Dialog::builder()
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name, so a screen reader announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Blind Reading"))
        .content_width(760)
        .content_height(720)
        .build();
    identify(&dialog, ids::READING_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scrolled));
    toolbar.add_bottom_bar(&bottom);
    dialog.set_child(Some(&toolbar));
    dialog.set_focus(Some(&what_value));

    let view = Rc::new(ReadingView {
        what: what.clone(),
        what_value: what_value.clone(),
        what_choose: what_choose.clone(),
        sample: sample.clone(),
        beside: beside.clone(),
        beside_filter,
        beside_change,
        beside_value: beside_value.clone(),
        beside_choose: beside_choose.clone(),
        style: style.clone(),
        reference_only,
        size: size.clone(),
        seed: seed.clone(),
        folder: folder.clone(),
        write: write.clone(),
        written,
        show_folder: show_folder.clone(),
        brief,
        reader: reader.clone(),
        read: read.clone(),
        score_folder: score_folder.clone(),
        other_reads: other_reads.clone(),
        font_answers: font_answers.clone(),
        reference_answers: reference_answers.clone(),
        score: score.clone(),
        result,
        spinner,
        progress,
        status,
        shown: RefCell::new(None),
    });
    view.follow();
    for d in [&what, &beside] {
        let view = Rc::downgrade(&view);
        d.connect_selected_notify(move |_| {
            if let Some(view) = view.upgrade() {
                view.follow();
            }
        });
    }

    // Choose…: the platform's file dialog fills the row that it sits in.
    let parent = shell.window.clone();
    let pick = move |target: adw::EntryRow, asks: &'static str, kind: Pick| {
        let parent = parent.clone();
        move |_: &gtk::Button| {
            let picker = gtk::FileDialog::builder().title(asks).build();
            let target = target.clone();
            let one = {
                let target = target.clone();
                move |r: Result<gtk::gio::File, gtk::glib::Error>| {
                    if let Ok(file) = r
                        && let Some(p) = file.path()
                    {
                        target.set_text(&p.display().to_string());
                    }
                }
            };
            // Several files or folders go into the row separated by
            // semicolons, as the person would type them.
            let several = move |r: Result<gtk::gio::ListModel, gtk::glib::Error>| {
                if let Ok(files) = r {
                    let paths: Vec<String> = (0..files.n_items())
                        .filter_map(|i| files.item(i))
                        .filter_map(|o| o.downcast::<gtk::gio::File>().ok())
                        .filter_map(|f| f.path())
                        .map(|p| p.display().to_string())
                        .collect();
                    if !paths.is_empty() {
                        target.set_text(&paths.join("; "));
                    }
                }
            };
            let none = gtk::gio::Cancellable::NONE;
            match kind {
                Pick::File => picker.open(Some(&parent), none, one),
                Pick::Folder => picker.select_folder(Some(&parent), none, one),
                Pick::Files => picker.open_multiple(Some(&parent), none, several),
                Pick::Folders => picker.select_multiple_folders(Some(&parent), none, several),
            }
        }
    };
    what_choose.connect_clicked(pick(
        what_value.clone(),
        tr!("Choose a file of characters"),
        Pick::File,
    ));
    beside_choose.connect_clicked(pick(
        beside_value.clone(),
        tr!(
            "Choose a reference font: a .designspace, a .ufo, or a built font (.ttf, .otf or .ttc)"
        ),
        Pick::File,
    ));
    folder_choose.connect_clicked(pick(
        folder.clone(),
        tr!("Choose the folder for the sheets"),
        Pick::Folder,
    ));
    score_folder_choose.connect_clicked(pick(
        score_folder.clone(),
        tr!("Choose the folder of the sheets to score."),
        Pick::Folder,
    ));
    other_reads_choose.connect_clicked(pick(
        other_reads.clone(),
        tr!("Choose the folder of the sheets to score."),
        Pick::Folders,
    ));
    font_answers_choose.connect_clicked(pick(
        font_answers.clone(),
        tr!("Choose the answer files"),
        Pick::Files,
    ));
    reference_answers_choose.connect_clicked(pick(
        reference_answers.clone(),
        tr!("Choose the answer files"),
        Pick::Files,
    ));

    // Each button, and Enter in a row of its part of the dialog.
    let on_write = {
        let shell = shell.clone();
        move || shell.reading_write()
    };
    let on_read = {
        let shell = shell.clone();
        move || shell.reading_read()
    };
    let on_score = {
        let shell = shell.clone();
        move || shell.reading_score()
    };
    let connect = |rows: &[&adw::EntryRow], button: &gtk::Button, act: Rc<dyn Fn()>| {
        for row in rows {
            let act = act.clone();
            row.connect_entry_activated(move |_| act());
        }
        button.connect_clicked(move |_| act());
    };
    connect(
        &[
            &what_value,
            &sample,
            &beside_value,
            &style,
            &size,
            &seed,
            &folder,
        ],
        &write,
        Rc::new(on_write),
    );
    connect(&[&reader], &read, Rc::new(on_read));
    connect(
        &[
            &score_folder,
            &other_reads,
            &font_answers,
            &reference_answers,
        ],
        &score,
        Rc::new(on_score),
    );
    let view_for_show = Rc::downgrade(&view);
    let window_for_show = shell.window.clone();
    show_folder.connect_clicked(move |_| {
        let Some(folder) = view_for_show
            .upgrade()
            .and_then(|v| v.shown.borrow().clone())
        else {
            return;
        };
        let launcher = gtk::FileLauncher::new(Some(&gtk::gio::File::for_path(folder)));
        launcher.launch(Some(&window_for_show), gtk::gio::Cancellable::NONE, |_| {});
    });
    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });
    // Close, Escape or the header bar's close button: a read under way
    // stops (see `Shell::set_reading_view`).
    let shell_for_closed = Rc::downgrade(&shell);
    dialog.connect_closed(move |_| {
        if let Some(shell) = shell_for_closed.upgrade() {
            shell.set_reading_view(None);
        }
    });
    shell.set_reading_view(Some(view));
    crate::app::present_named(&dialog, &shell.window);
}

/// What a Choose… button picks.
#[derive(Debug, Clone, Copy)]
enum Pick {
    File,
    Folder,
    Files,
    Folders,
}
