//! libadwaita application: header bar with a primary menu, specimen grid,
//! status label.
//!
//! Every control the blackbox driver needs carries its shared identifier as
//! its accessible name, so AT-SPI exposes the same names on every platform.

use loveletter_ui_text::{tr, trf};
use std::borrow::Cow;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::model::{NoteStatus, NoteTarget};
use loveletter_font::{
    Error, FontStore, GlyphStatus, Metrics, Op, RecentFonts, WaitNotice, kern_value, layout_text,
};
use loveletter_format::FamilySession;
use loveletter_render::{
    Scene, SceneOptions, break_columns, column_scene, columns_sha, glyph_scene, layout_sha,
    natural_line_height, outline_sha, text_scene,
};
use loveletter_ui_ids as ids;

use crate::draw::{Palette, draw_scene};
use crate::grid::{CellContent, CellMenu};
use crate::identifier::identify;

/// The name that this app gives its sessions. The font crate counts the marks
/// made under it as the person's own, as it does for every name on its list.
pub(crate) const ACTOR: &str = loveletter_font::join_marks::LINUX_APP;

pub const APP_ID: &str = "nettsundere.loveletter";

/// How many characters the Compare Characters dialog lists and draws.
const COMPARE_ROWS: usize = 48;

/// What the shell owns for the lifetime of the app. GTK is single-threaded,
/// so shared ownership through `Rc<RefCell>` is the platform's own pattern.
#[derive(Debug)]
pub struct Shell {
    pub window: adw::ApplicationWindow,
    status: gtk::Label,
    /// Whether the font is done, on the status row: `font score`'s first line.
    score: gtk::Label,
    /// A score being computed on a background thread; the tick collects it.
    score_pending:
        RefCell<Option<std::sync::mpsc::Receiver<loveletter_font::Result<loveletter_font::Score>>>>,
    /// The font changed while a score was running: score again when it arrives.
    score_dirty: std::cell::Cell<bool>,
    /// Print Sample Page is drawing its pages or its dialog is up.
    pub printing: std::cell::Cell<bool>,
    /// The last score that arrived, so that the briefing ends with it, as the
    /// CLI's does.
    last_score: RefCell<Option<loveletter_font::Score>>,
    last_change: gtk::Label,
    popover: gtk::Popover,
    recent_box: gtk::Box,
    clear_recent: gtk::Button,
    undo: gtk::Button,
    redo: gtk::Button,
    /// Font › Stop Auto Kern: enabled while the font has an automatic
    /// kerning run, followed or waiting.
    stop_auto_kern: gtk::Button,
    /// Glyph › Redraw Ligature: enabled while the glyph field names a
    /// ligature of letters, the only kind of glyph that it can draw again
    /// from its letters.
    redraw_ligature: gtk::Button,
    absorb_overrides: gtk::Button,
    fit_skeleton: gtk::Button,
    left_form: gtk::Button,
    wide_form: gtk::Button,
    add_flourish: gtk::Button,
    remove_flourish: gtk::Button,
    /// Font › Join Letters: ticked while the font's letters join.
    join_letters: gtk::CheckButton,
    /// The dialog that Join Letters shows while it works, and its work.
    join_dialog: RefCell<Option<crate::join_letters::JoinLettersDialog>>,
    join_readiness: RefCell<Option<crate::join_letters::JoinReadinessDialog>>,
    join_task: RefCell<Option<JoinTask>>,
    /// The dialog that Even the Colour shows while it works, and its work.
    even_dialog: RefCell<Option<crate::even_colour::EvenColourDialog>>,
    even_task: RefCell<Option<WriteTask<loveletter_font::EvenChange>>>,
    /// **Fix** in the Check window: `font review --fix` run through the
    /// loveletter command, and what it ran.
    fix_task: RefCell<Option<WriteTask<loveletter_format::FixRun>>>,
    /// **Release Check** in the Check window: `font release-check` run
    /// through the loveletter command, and what the gate found.
    release_task: RefCell<Option<WriteTask<loveletter_format::ReleaseRun>>>,
    /// The gate's findings as rows at the top of the Check window's list,
    /// until the font changes.
    release_rows: RefCell<Vec<loveletter_font::CheckRow>>,
    /// Font › Compare Characters…: its dialog while it is up, and `font
    /// compare` run through the loveletter command.
    compare_chars: RefCell<Option<crate::compare_chars::CompareCharsView>>,
    compare_chars_task: RefCell<Option<WriteTask<loveletter_format::CompareRun>>>,
    /// Font › Compare Text…: its window while it is up, `render rows` run
    /// through the loveletter command with the picture that the run writes,
    /// and whether the rows changed while a run was going.
    compare_text: RefCell<Option<Rc<crate::compare_text::CompareTextView>>>,
    compare_text_task: RefCell<Option<WriteTask<loveletter_format::TextRowsRun>>>,
    compare_text_picture: RefCell<Option<PathBuf>>,
    compare_text_again: std::cell::Cell<bool>,
    /// Font › Blind Reading…: its dialog while it is up, its run, whether
    /// that run scores (else it writes sheets), and the folder that the
    /// sheets went into last, which the dialog starts with next time.
    reading: RefCell<Option<Rc<crate::reading::ReadingView>>>,
    reading_task: RefCell<Option<WriteTask<ReadingDone>>>,
    reading_scores: std::cell::Cell<bool>,
    reading_folder: RefCell<Option<PathBuf>>,
    /// While Read Sheets runs: the flag that stops it, and the folder read
    /// with its number of sheets, for the progress line.
    reading_stop: RefCell<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>>,
    reading_progress: RefCell<Option<(PathBuf, usize)>>,
    /// Short notices over the main window, such as a read that a closed
    /// dialog stopped.
    toasts: adw::ToastOverlay,
    /// The rows that the check last gave, so the gate's rows can join them.
    check_rows: RefCell<Vec<loveletter_font::CheckRow>>,
    balance_dialog: RefCell<Option<crate::even_colour::EvenColourDialog>>,
    balance_task: RefCell<Option<WriteTask<loveletter_font::han_balance::BalanceChange>>>,
    compose_stale_dialog: RefCell<Option<crate::even_colour::EvenColourDialog>>,
    compose_stale_task: RefCell<Option<WriteTask<loveletter_font::han_compose::ComposedAgain>>>,
    /// The dialog that Auto Kern shows while it works, and its work.
    auto_kern_dialog: RefCell<Option<crate::auto_kern::AutoKernDialog>>,
    auto_kern_task: RefCell<Option<WriteTask<loveletter_format::Kerned>>>,
    /// Font › Compose Han…: the dialog, and its work once Compose starts it.
    compose_han_dialog: RefCell<Option<Rc<crate::compose_han::ComposeHanDialog>>>,
    compose_han_task: RefCell<Option<WriteTask<loveletter_font::han_missing::HanComposed>>>,
    /// The pen that Pen Advice's Apply is writing off the main thread, and the
    /// dialog that shows this.
    pen_task: RefCell<Option<WriteTask<loveletter_format::Rekerned>>>,
    pen_writing: RefCell<Option<crate::pen_advice::PenWriting>>,
    /// Set when Quit was chosen while long work (Join Letters, Even the
    /// Colour, Auto Kern) was writing. The app quits once the write is done,
    /// never halfway through it.
    quit_after_write: std::cell::Cell<bool>,
    /// Font › Natural Variation: ticked while the font's letters vary.
    natural_variation: gtk::CheckButton,
    /// Font › Vertical Text: ticked while the font is set vertically.
    vertical_text: gtk::CheckButton,
    /// Font › Proportional Advances: ticked while the font carries them.
    proportional: gtk::CheckButton,
    /// Font › One Pen for Ideographs: ticked while the font draws every
    /// ideograph with one pen.
    one_pen: gtk::CheckButton,
    /// Font › Even the Colour: grey while the font draws every ideograph
    /// with one pen, and its tooltip then says why.
    even_colour: gtk::Button,
    /// Font › Auto Kern Vertical: offered while the font is set vertically.
    /// Otherwise it is grey, and its tooltip explains why. Its work runs
    /// under the Auto Kern dialog.
    auto_kern_vertical: gtk::Button,
    auto_kern_vertical_task:
        RefCell<Option<WriteTask<loveletter_font::vertical_kerning::VerticalKerning>>>,
    /// Under the preview while it shows a column: how many of its pairs
    /// the vertical kerning moved.
    preview_vertical_pairs: gtk::Label,
    /// The Kerning Check while it is open. It reads the font again whenever
    /// the font changes, whoever changed it.
    kerning_check: RefCell<Option<std::rc::Weak<crate::kerning_check::Sheet>>>,
    /// The changes that Undo and Redo name right now. Pressing one undoes or
    /// redoes exactly that change, never a newer one that it did not show.
    undo_target: std::cell::Cell<Option<u64>>,
    redo_target: std::cell::Cell<Option<u64>>,
    /// The glyph grid. It makes cells only for the rows on screen, from
    /// `grid_store`, one item per glyph in grid order.
    grid: gtk::GridView,
    grid_store: gtk::gio::ListStore,
    /// The grid's right-click menu: Copy Character, Copy Glyph Name.
    cell_menu: CellMenu,
    /// What each cell of the grid shows now, in grid order. It keeps the
    /// cheap part of the content (without the parsed scene), so that a refresh
    /// rebuilds only the cells whose content changed instead of the whole grid.
    grid_cells: RefCell<Vec<GridCellSpec>>,
    preview_text: gtk::Entry,
    editor_field: gtk::Entry,
    editor: RefCell<Option<Rc<crate::editor::Editor>>>,
    /// The "Import Letters from a Picture" window while it is open.
    boxes: RefCell<Option<Rc<crate::boxes::BoxesWindow>>>,
    /// Set while the editor's own controls are being filled, so their
    /// change signals do not commit ops.
    editor_filling: std::cell::Cell<bool>,
    preview: gtk::DrawingArea,
    preview_scene: Rc<RefCell<Option<Scene>>>,
    /// Which master the preview draws with, and the names that it can pick from.
    preview_master: gtk::DropDown,
    /// Which style of the family is open.
    style_switch: gtk::DropDown,
    /// "This style only" beside the switcher: the scope that every edit
    /// follows, shared with the editor's checkbox. Also the caption shown
    /// while it is on.
    style_only: gtk::CheckButton,
    edit_scope: gtk::Label,
    style_names: gtk::StringList,
    /// Set while the app fills the switcher, so that the filling is not taken
    /// for a choice.
    style_filling: std::cell::Cell<bool>,
    master_names: gtk::StringList,
    /// One slider per axis, drawn beside the preview.
    axis_sliders: Rc<crate::preview::AxisSliders>,
    session: RefCell<Option<FamilySession>>,
    /// The shell itself, for the callbacks that it hands out and that must
    /// reach it later (the session's wait notice).
    this: RefCell<std::rc::Weak<Shell>>,
    /// The folder that the last font was created in; proposed next time.
    pub last_folder: RefCell<Option<PathBuf>>,
    /// The Preferences dialog while it is open.
    settings: RefCell<Option<adw::PreferencesDialog>>,
    /// The Check dialog's list while it is open; it follows every change.
    check: RefCell<Option<crate::check::CheckView>>,
    /// The Join Check list while it is open.
    join_check: RefCell<Option<crate::join_check::JoinCheckView>>,
    /// The "Notes" dialog while it is open.
    notes: RefCell<Option<Rc<crate::notes::NotesView>>>,
    /// ☰ > History…, while it is up.
    history: RefCell<Option<Rc<crate::history::HistoryView>>>,
    /// ☰ > Kerning Pairs…, while it is up.
    pairs: RefCell<Option<Rc<crate::kerning_pairs::PairsView>>>,
    /// The Check list's rows being computed off the main thread; the tick
    /// collects them.
    check_job: RefCell<loveletter_font::CheckJob>,
    /// The Proof dialog while it is open, and its proofs being drawn off the
    /// main thread; the tick collects them.
    proof: RefCell<Option<crate::proof::ProofView>>,
    proof_job: RefCell<loveletter_render::ProofJob>,
    /// The preview's Features button and the list that its popover shows.
    features_button: gtk::MenuButton,
    features_list: gtk::Box,
    /// The Vertical box beside it: the preview is a column, top to
    /// bottom, while it is on.
    preview_vertical: gtk::CheckButton,
    /// Where the preview stands: a strip for a line, a pane at the window's
    /// right edge for a column.
    preview_place: crate::preview_place::PreviewPlace,
    /// The features that the preview has on and the language of its text,
    /// per open font (its file), for as long as the app runs.
    preview_features: RefCell<std::collections::HashMap<PathBuf, PreviewFeatures>>,
    /// Edits of this window that found the font held by another process.
    /// They are written off the main thread one at a time, in the order that
    /// they were made (see `Shell::edit`).
    later_edits: RefCell<std::collections::VecDeque<LaterEdit>>,
    /// What the status line showed before it reported that the font is held.
    status_before_wait: RefCell<Option<String>>,
    /// What the edit now arriving from off the main thread kerned again.
    /// `show_rekern` reports it as it does for an edit made in place.
    landed_rekern: std::cell::Cell<Option<(usize, bool)>>,
}

/// What an action does once its edit is applied, or refused.
type AfterEdit = Box<dyn FnOnce(&Shell)>;

/// An edit of this window that found the font held by another process (an
/// agent mid-save). A session of its own writes it off the main thread, and
/// waits until the hold ends, the way an agent's command would. Meanwhile
/// the window keeps responding, and its status line reports that the font
/// is held. What the action does once the edit is applied waits here with
/// it (see [`Shell::edit`]).
struct LaterEdit {
    /// The write, until it is started: edits start one at a time, in the
    /// order they were made, each on a session of its own.
    write: Option<Box<dyn FnOnce() -> Option<Landed> + Send>>,
    task: Option<loveletter_font::BackgroundTask<Option<Landed>>>,
    /// The written edit, while this window has not taken it in yet, and how
    /// many ticks it has waited for that.
    landed: Option<Landed>,
    waited: u8,
    /// What the action does once the edit is applied, or refused.
    then: Option<AfterEdit>,
    /// Whether the status line reports that the font is held while this edit
    /// waits. It does for an edit that found the font held, not for work that
    /// always writes off the main thread under a dialog of its own.
    says_held: bool,
}

impl std::fmt::Debug for LaterEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaterEdit")
            .field("started", &self.write.is_none())
            .field("landed", &self.landed.is_some())
            .finish()
    }
}

/// What an edit written off the main thread left for the window: where the
/// history stands now (the window has taken the edit in once its own position
/// reaches it), what the edit carried to the family's other styles, and what
/// it kerned again.
#[derive(Debug)]
struct Landed {
    cursor: u64,
    carry: Vec<loveletter_format::StyleCarry>,
    only: bool,
    rekerned: usize,
    kerning_waited: bool,
}

/// How many ticks the window looks for an edit written off the main
/// thread before it goes on without having seen it: ten seconds.
const LANDING_LOOKS: u8 = 20;

/// Whether the font that `session` edits is free to edit now: nobody holds it
/// (an agent mid-save does, for the moment of its write). The probe takes
/// the lock without waiting and releases it straight away.
fn font_is_free(session: &FamilySession) -> bool {
    loveletter_font::hold_against_edits(session.store().root()).is_some()
}

/// What a join reports besides its op: how many letters join, the letters
/// left apart with the reason, and the forms kept as drawn by hand.
type JoinExtra = loveletter_format::JoinedLetters;

/// Join Letters at work off the main thread: which way (on or off), the other
/// styles that it joins too (named once it writes), and the written join
/// while the window has not taken it in yet, with how many ticks it waited.
#[derive(Debug)]
struct JoinTask {
    task: loveletter_font::CommittingTask<
        loveletter_font::Result<Option<loveletter_format::WorkedOut<JoinExtra>>>,
    >,
    on: bool,
    others: Vec<String>,
    written: Option<loveletter_format::WorkedOut<JoinExtra>>,
    waited: u8,
}

/// Work that ends in a write (Even the Colour, Auto Kern). A session of its
/// own computes and writes it off the main thread, the way an agent's
/// command would (see `loveletter_format::SessionPlace`). The struct holds
/// the task and how far it got, where it can tell (done of total). Once the
/// task wrote, it also holds what it wrote while this window has not taken
/// it in yet, with how many ticks it waited for that. The main thread only
/// follows the write, as it follows any other, so the window keeps
/// responding however large the font.
#[derive(Debug)]
struct WriteTask<T> {
    task: loveletter_font::CommittingTask<
        loveletter_font::Result<Option<loveletter_format::Worked<T>>>,
    >,
    progress: std::sync::Arc<(
        std::sync::atomic::AtomicUsize,
        std::sync::atomic::AtomicUsize,
    )>,
    written: Option<loveletter_format::WorkedOut<T>>,
    waited: u8,
    /// The font that the work writes. The window may open another font
    /// while the work runs; its result then belongs to the first font and
    /// is not taken into the second ([`WriteEnd::Elsewhere`]).
    font: std::path::PathBuf,
}

impl<T: Send + 'static> WriteTask<T> {
    /// Start `work` off the main thread; it may report how far it got.
    fn start(
        font: std::path::PathBuf,
        work: impl FnOnce(
            &loveletter_font::Commit,
            &dyn Fn(usize, usize),
        ) -> loveletter_font::Result<Option<loveletter_format::Worked<T>>>
        + Send
        + 'static,
    ) -> Self {
        let progress = std::sync::Arc::new((
            std::sync::atomic::AtomicUsize::new(0),
            std::sync::atomic::AtomicUsize::new(0),
        ));
        let told = progress.clone();
        let task = loveletter_font::CommittingTask::start(move |commit| {
            work(commit, &|done, total| {
                told.0.store(done, std::sync::atomic::Ordering::Relaxed);
                told.1.store(total, std::sync::atomic::Ordering::Relaxed);
            })
        });
        WriteTask {
            task,
            progress,
            written: None,
            font,
            waited: 0,
        }
    }

    /// How far the work got: done of total (0 of 0 when it cannot tell).
    fn progress(&self) -> (usize, usize) {
        (
            self.progress.0.load(std::sync::atomic::Ordering::Relaxed),
            self.progress.1.load(std::sync::atomic::Ordering::Relaxed),
        )
    }
}

/// What a run of the Blind Reading dialog came back with: the sheets that
/// `font reading sheets` wrote (and the folder they went into), what `font
/// reading score` found, what `font reading read` read (and the folder), or
/// a read that Close stopped.
#[derive(Debug)]
enum ReadingDone {
    Written(loveletter_format::ReadingSheetsRun, PathBuf),
    Scored(loveletter_format::ReadingScoreRun),
    Read(loveletter_format::ReadingReadRun, PathBuf),
    Stopped,
}

/// What a [`WriteTask`] came to, once this window has taken in its write.
enum WriteEnd<T> {
    Written(loveletter_format::WorkedOut<T>),
    /// The work found nothing to change; nothing was written.
    Unchanged(T),
    Failed(loveletter_font::Error),
    /// Cancelled, or the work ended without a result.
    Stopped,
    /// The work ended after this window opened another font: whatever it
    /// wrote went to the font that it started on, named here, and nothing of
    /// it is taken into the font that the window shows now.
    Elsewhere(std::path::PathBuf),
}

/// A font as a status line names it: the file's name without its
/// extension (`SeaOfLove`), or the whole path when it has none.
fn font_label(font: &std::path::Path) -> String {
    font.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| font.display().to_string())
}

/// The features that the preview has on, in the order that they apply, and
/// the language of its text (for `locl`).
type PreviewFeatures = (Vec<loveletter_font::AlternateFeature>, Option<String>);

pub fn run() -> i32 {
    loveletter_ui_text::set_language(language_in_effect());
    // An edit waits a while for an agent's save, and the status line shows
    // the wait.
    loveletter_font::session::set_edit_wait(loveletter_font::session::APP_EDIT_WAIT);
    let app = adw::Application::builder()
        .application_id(APP_ID)
        // HANDLES_OPEN delivers the font path; NON_UNIQUE lets several
        // instances run side by side, which the blackbox tests rely on.
        .flags(gtk::gio::ApplicationFlags::HANDLES_OPEN | gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    // Before the first window: tell screen readers, and the layout checks,
    // the boxes that the controls are drawn in.
    app.connect_startup(|_| {
        crate::accessible_bounds::report_drawn_boxes();
        crate::about::use_the_envelope_icon();
    });
    app.connect_activate(|app| {
        build_ui(app, None);
    });
    app.connect_open(|app, files, _hint| {
        let path = files.first().and_then(|f| f.path());
        build_ui(app, path.as_deref());
    });
    app.run().into()
}

/// Ctrl+Z (Ctrl+Shift+Z) in a text field undoes its typing first. The
/// application's accelerator receives the key before the field does. So it
/// passes the key to the field's own undo, and steps the font's history only
/// when the field had no typing to undo. Returns whether anything was undone.
fn undo_typing(app: &adw::Application, undo: bool) -> bool {
    let Some(focus) = app.active_window().and_then(|w| GtkWindowExt::focus(&w)) else {
        return false;
    };
    if let Some(text) = focus.downcast_ref::<gtk::Text>() {
        let before = text.text();
        let _ = text.activate_action(if undo { "text.undo" } else { "text.redo" }, None);
        return text.text() != before;
    }
    if let Some(view) = focus.downcast_ref::<gtk::TextView>() {
        let buffer = view.buffer();
        let can = if undo {
            buffer.can_undo()
        } else {
            buffer.can_redo()
        };
        if can {
            if undo {
                buffer.undo();
            } else {
                buffer.redo();
            }
        }
        return can;
    }
    false
}

/// Typing done before the font's latest change no longer counts as current
/// typing. Once the font changes (here, by an agent, or by undo itself),
/// Ctrl+Z goes to the font, not back to a field that was typed in and left
/// earlier. Turning a field's undo off clears its undo history, and the code
/// turns it straight back on.
fn forget_typing() {
    fn clear(widget: &gtk::Widget) {
        if let Some(text) = widget.downcast_ref::<gtk::Text>()
            && text.enables_undo()
        {
            text.set_enable_undo(false);
            text.set_enable_undo(true);
        }
        if let Some(view) = widget.downcast_ref::<gtk::TextView>() {
            let buffer = view.buffer();
            if buffer.enables_undo() {
                buffer.set_enable_undo(false);
                buffer.set_enable_undo(true);
            }
        }
        let mut child = widget.first_child();
        while let Some(widget) = child {
            clear(&widget);
            child = widget.next_sibling();
        }
    }
    for window in gtk::Window::list_toplevels() {
        clear(&window);
    }
}

fn build_ui(app: &adw::Application, font: Option<&Path>) {
    // A long message (the error for a font that cannot be read is long)
    // wraps rather than widening the window past the screen, where its menu
    // could no longer open. It wraps rather than being cut, so that the
    // person can read the reason in full.
    let status = gtk::Label::builder()
        .label(ids::status_no_font())
        .halign(gtk::Align::Start)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .max_width_chars(80)
        .margin_start(16)
        .margin_end(16)
        .margin_top(8)
        .margin_bottom(8)
        .build();
    identify(&status, ids::STATUS_LABEL);
    // What another process last did to the font, at the end of the same line.
    // A long line (a join names every capital that it set apart, and why)
    // wraps, as the status does, rather than widening the window past the
    // screen.
    let last_change = gtk::Label::builder()
        .label("")
        .halign(gtk::Align::End)
        .xalign(1.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .max_width_chars(60)
        .hexpand(true)
        .margin_end(16)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&last_change, ids::LAST_CHANGE_LABEL);
    // Between them: whether the font is done, or the first thing in the way
    // and the command that moves it, in `font score`'s words.
    let score = gtk::Label::builder()
        .label("")
        .halign(gtk::Align::Start)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    identify(&score, ids::SCORE_LABEL);
    let status_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    status_row.append(&status);
    status_row.append(&score);
    status_row.append(&last_change);

    // The grid makes a cell only for the rows on screen and fills it when it
    // shows a glyph there (the filling is connected once the shell exists,
    // since it reads the font). A font of twenty thousand glyphs then keeps a
    // few dozen cells, and the accessibility tree a few dozen nodes.
    let grid_store = gtk::gio::ListStore::new::<gtk::glib::BoxedAnyObject>();
    let cells = gtk::SignalListItemFactory::new();
    cells.connect_setup(|_, item| {
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            item.set_child(Some(&crate::grid::empty_cell()));
        }
    });
    let grid = gtk::GridView::builder()
        .model(&gtk::NoSelection::new(Some(grid_store.clone())))
        .factory(&cells)
        // Tab leaves the grid after one cell, and the arrow keys move from
        // cell to cell. With GTK's default, Tab stopped on every glyph of
        // the font before it reached the next control.
        .tab_behavior(gtk::ListTabBehavior::Item)
        .min_columns(1)
        .max_columns(64)
        .margin_start(12)
        .margin_end(12)
        .margin_top(12)
        .margin_bottom(12)
        .build();
    identify(&grid, ids::GLYPH_LIST);
    crate::captions::caption(&grid, crate::captions::Place::Name, || tr!("Glyphs"));
    let cell_menu = CellMenu::new(&grid);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&grid)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();

    // Preview strip along the top: a line of text, drawn with the font, and
    // beside it the glyph to open in the editor.
    let preview_text = gtk::Entry::builder()
        .text(ids::PREVIEW_DEFAULT_TEXT)
        .placeholder_text(tr!("Type to preview"))
        .hexpand(true)
        .build();
    identify(&preview_text, ids::PREVIEW_TEXT);
    crate::captions::caption(&preview_text, crate::captions::Place::Name, || {
        tr!("Preview text")
    });
    // Which master the line is drawn with: the font's own style, or one of
    // its masters, as `layout --master` takes it.
    let master_names = gtk::StringList::new(&[ids::PREVIEW_DEFAULT_MASTER]);
    let preview_master = gtk::DropDown::builder()
        .model(&master_names)
        .tooltip_text(tr!("Preview master"))
        .build();
    identify(&preview_master, ids::PREVIEW_MASTER);
    // The style switcher opens the strip: which style of the family the
    // grid, preview and editor show.
    let style_names = gtk::StringList::new(&[]);
    let style_switch = gtk::DropDown::builder()
        .model(&style_names)
        .tooltip_text(tr!("Style"))
        .sensitive(false)
        .build();
    identify(&style_switch, ids::STYLE_POPUP);
    crate::captions::caption(&style_switch, crate::captions::Place::Tooltip, || {
        tr!("Style")
    });
    // The edit scope, where the edits are made. "This style only" keeps them
    // in the open style (as `--only` does), menu and sheet edits included.
    // The caption shows this while it is on.
    let style_only = gtk::CheckButton::new();
    crate::captions::caption(&style_only, crate::captions::Place::ButtonLabel, || {
        tr!("This style only")
    });
    identify(&style_only, ids::STYLE_ONLY);
    style_only.set_sensitive(false);
    let edit_scope = gtk::Label::new(None);
    edit_scope.add_css_class("accent");
    identify(&edit_scope, ids::EDIT_SCOPE);
    let editor_field = gtk::Entry::builder()
        .placeholder_text(tr!("Glyph to edit"))
        .width_chars(10)
        .build();
    identify(&editor_field, ids::EDITOR_GLYPH_FIELD);
    crate::captions::caption(&editor_field, crate::captions::Place::Name, || {
        tr!("Glyph to edit")
    });
    let edit_button = gtk::Button::new();
    crate::captions::caption(&edit_button, crate::captions::Place::ButtonLabel, || {
        tr!("Edit")
    });
    crate::captions::caption(&preview_text, crate::captions::Place::Placeholder, || {
        tr!("Type to preview")
    });
    crate::captions::caption(&preview_master, crate::captions::Place::Tooltip, || {
        tr!("Preview master")
    });
    crate::captions::caption(&editor_field, crate::captions::Place::Placeholder, || {
        tr!("Glyph to edit")
    });
    identify(&edit_button, ids::EDITOR_OPEN);
    // Which features' alternates the line shows: a popover of checkboxes,
    // matching what `layout --features` takes. The label names the ones that
    // are on.
    let features_list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .margin_start(8)
        .margin_end(8)
        .margin_top(8)
        .margin_bottom(8)
        .build();
    let features_popover = gtk::Popover::builder().child(&features_list).build();
    identify(&features_popover, ids::PREVIEW_FEATURES_POPOVER);
    crate::captions::caption(&features_popover, crate::captions::Place::Name, || {
        tr!("Alternates in the preview")
    });
    let features_button = gtk::MenuButton::builder()
        .label(ids::preview_features_title(&[], None))
        .popover(&features_popover)
        .tooltip_text(tr!("Show the alternates of a feature in the preview"))
        .build();
    identify(&features_button, ids::PREVIEW_FEATURES);
    // Vertical: the line stands as a column, top to bottom, with the font's
    // vertical forms on, as `render text --vertical` sets it.
    let preview_vertical = gtk::CheckButton::new();
    crate::captions::caption(
        &preview_vertical,
        crate::captions::Place::ButtonLabel,
        || tr!("Vertical"),
    );
    crate::captions::caption(&preview_vertical, crate::captions::Place::Tooltip, || {
        tr!("Set the preview as a column, top to bottom, in a pane at the right")
    });
    identify(&preview_vertical, ids::PREVIEW_VERTICAL);
    // Two rows, grouped by what the person does. The font's row: which style,
    // where edits go, and at the right the glyph to open. The preview's row:
    // the line of text takes the width, and the controls for how it is drawn
    // sit beside it. The scope caption shortens rather than widen the window.
    edit_scope.set_hexpand(true);
    edit_scope.set_xalign(0.0);
    edit_scope.set_ellipsize(gtk::pango::EllipsizeMode::End);
    editor_field.set_hexpand(true);
    editor_field.set_halign(gtk::Align::End);
    preview_text.set_size_request(ids::PREVIEW_TEXT_MIN_WIDTH as i32, -1);
    let font_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    font_row.append(&style_switch);
    font_row.append(&style_only);
    font_row.append(&edit_scope);
    font_row.append(&editor_field);
    font_row.append(&edit_button);
    let preview_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    preview_row.append(&preview_text);
    preview_row.append(&features_button);
    preview_row.append(&preview_vertical);
    preview_row.append(&preview_master);
    let strip = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_start(16)
        .margin_end(16)
        .margin_top(12)
        .build();
    strip.append(&font_row);
    strip.append(&preview_row);
    let preview_scene: Rc<RefCell<Option<Scene>>> = Rc::new(RefCell::new(None));
    // A strip for a line, and a pane at the window's right edge for a
    // column (see `preview_place`, which sets its size and margins).
    let preview = gtk::DrawingArea::builder()
        .accessible_role(gtk::AccessibleRole::Img)
        .build();
    identify(&preview, ids::PREVIEW_VIEW);
    crate::captions::caption(&preview, crate::captions::Place::Name, || tr!("Preview"));
    preview.update_property(&[Property::Description(&ids::preview_value("-"))]);
    // Under the column in its pane: how many of its pairs the font's
    // vertical kerning moved, as `render text --vertical` reports them.
    // Hidden while the preview sets a line.
    let preview_vertical_pairs = gtk::Label::builder()
        .label("")
        .xalign(0.0)
        .visible(false)
        .css_classes(vec!["dim-label", "caption"])
        .build();
    identify(&preview_vertical_pairs, ids::PREVIEW_VERTICAL_PAIRS);
    let scene_for_draw = preview_scene.clone();
    preview.set_draw_func(move |area, cr, width, height| {
        if let Some(scene) = scene_for_draw.borrow().as_ref() {
            let palette = Palette::from_widget(area);
            draw_scene(cr, scene, f64::from(width), f64::from(height), &palette);
        }
    });

    let new_font = menu_button(|| tr!("New Font\u{2026}"), ids::MENU_NEW_FONT);
    let import_letters = menu_button(
        || tr!("Import Letters from a Picture\u{2026}"),
        ids::MENU_IMPORT_LETTERS,
    );
    let open = menu_button(|| tr!("Open\u{2026}"), ids::MENU_OPEN);
    let import_font = menu_button(|| tr!("Import Font\u{2026}"), ids::MENU_IMPORT_FONT);
    let export = menu_button(|| tr!("Export\u{2026}"), ids::MENU_EXPORT);
    let web_specimen = menu_button(
        || tr!("Export Web Specimen\u{2026}"),
        ids::MENU_WEB_SPECIMEN,
    );
    let release_web = menu_button(|| tr!("Release for the Web\u{2026}"), ids::MENU_RELEASE_WEB);
    let sample_phrases = menu_button(
        || tr!("Sample Page Phrases\u{2026}"),
        ids::MENU_SAMPLE_PHRASES,
    );
    let print_sample = menu_button(|| tr!("Print Sample Page\u{2026}"), ids::MENU_PRINT_SAMPLE);
    let masters = menu_button(|| tr!("Masters\u{2026}"), ids::MENU_MASTERS);
    let compare = menu_button(|| tr!("Compare With\u{2026}"), ids::MENU_COMPARE);
    let compare_chars = menu_button(
        || tr!("Compare Characters\u{2026}"),
        ids::MENU_COMPARE_CHARS,
    );
    let compare_text = menu_button(|| tr!("Compare Text\u{2026}"), ids::MENU_COMPARE_TEXT);
    let blind_reading = menu_button(|| tr!("Blind Reading\u{2026}"), ids::MENU_BLIND_READING);
    let check = menu_button(|| tr!("Check\u{2026}"), ids::MENU_CHECK);
    let proof = menu_button(|| tr!("Proof\u{2026}"), ids::MENU_PROOF);
    let apply_suggestion = menu_button(|| tr!("Apply Suggested Style"), ids::MENU_APPLY_SUGGESTION);
    let auto_kern = menu_button(|| tr!("Auto Kern"), ids::MENU_AUTO_KERN);
    let kern_voice = menu_button(|| tr!("Kerning Voice\u{2026}"), ids::MENU_KERN_VOICE);
    let reference_fonts = menu_button(|| tr!("Reference Fonts\u{2026}"), ids::MENU_REFERENCE_FONTS);
    let auto_kern_words = menu_button(|| tr!("Auto Kern from Words"), ids::MENU_AUTO_KERN_WORDS);
    let stop_auto_kern = menu_button(|| tr!("Stop Auto Kern"), ids::MENU_STOP_AUTO_KERN);
    stop_auto_kern.set_sensitive(false);
    let auto_kern_vertical =
        menu_button(|| tr!("Auto Kern Vertical"), ids::MENU_AUTO_KERN_VERTICAL);
    auto_kern_vertical.set_sensitive(false);
    auto_kern_vertical.set_tooltip_text(Some(&ids::auto_kern_vertical_reason()));
    let kerning_check = menu_button(|| tr!("Kerning Check\u{2026}"), ids::MENU_KERNING_CHECK);
    let spacing = menu_button(|| tr!("Spacing & Kerning\u{2026}"), ids::MENU_SPACING);
    let space_font = menu_button(|| tr!("Space All Glyphs"), ids::MENU_SPACE_FONT);
    let redraw_font = menu_button(|| tr!("Redraw All Glyphs"), ids::MENU_REDRAW_FONT);
    let copy_briefing = menu_button(|| tr!("Copy Agent Briefing"), ids::MENU_COPY_BRIEFING);
    let new_glyph = menu_button(|| tr!("New Glyph\u{2026}"), ids::MENU_GLYPH_NEW);
    let delete_glyph = menu_button(|| tr!("Delete Glyph"), ids::MENU_GLYPH_DELETE);
    let derive_glyph = menu_button(|| tr!("Derive Glyph"), ids::MENU_GLYPH_DERIVE);
    let redraw_ligature = menu_button(|| tr!("Redraw Ligature"), ids::MENU_GLYPH_REDRAW_LIGATURE);
    redraw_ligature.set_sensitive(false);
    let absorb_overrides = menu_button(|| tr!("Absorb Outline Overrides"), ids::MENU_GLYPH_ABSORB);
    absorb_overrides.set_sensitive(false);
    let fit_skeleton = menu_button(
        || tr!("Fit Skeleton to Outline"),
        ids::MENU_GLYPH_FIT_SKELETON,
    );
    fit_skeleton.set_sensitive(false);
    let left_form = menu_button(|| tr!("Draw Left Form"), ids::MENU_GLYPH_LEFT_FORM);
    left_form.set_sensitive(false);
    let wide_form = menu_button(|| tr!("Draw Wide Form"), ids::MENU_GLYPH_WIDE_FORM);
    wide_form.set_sensitive(false);
    let add_flourish = menu_button(|| tr!("Add Flourish"), ids::MENU_GLYPH_FLOURISH);
    add_flourish.set_sensitive(false);
    crate::captions::caption(&add_flourish, crate::captions::Place::Tooltip, || {
        tr!(
            "Give the glyph the flourish that fits it: a canopy over a capital, a sweep under a descender, a longer crossbar"
        )
    });
    let remove_flourish = menu_button(|| tr!("Remove Flourish"), ids::MENU_GLYPH_REMOVE_FLOURISH);
    remove_flourish.set_sensitive(false);
    crate::captions::caption(&remove_flourish, crate::captions::Place::Tooltip, || {
        tr!("Take the flourish off the glyph, so that it is drawn as it was before")
    });
    let derive_all = menu_button(|| tr!("Derive All Glyphs"), ids::MENU_GLYPH_DERIVE_ALL);
    let metrics = menu_button(|| tr!("Metrics\u{2026}"), ids::MENU_METRICS);
    let rename = menu_button(|| tr!("Names and Licence\u{2026}"), ids::MENU_RENAME);
    let add_style = menu_button(|| tr!("Add Style\u{2026}"), ids::MENU_ADD_STYLE);
    let remove_style = menu_button(|| tr!("Remove Style\u{2026}"), ids::MENU_REMOVE_STYLE);
    let compose = menu_button(
        || tr!("Compose Ligatures\u{2026}"),
        ids::MENU_COMPOSE_LIGATURES,
    );
    let add_features = menu_button(
        || tr!("Add Standard Features\u{2026}"),
        ids::MENU_ADD_FEATURES,
    );
    let monospace = menu_button(|| tr!("Monospace\u{2026}"), ids::MENU_MONOSPACE);
    let pen_advice = menu_button(|| tr!("Pen Advice\u{2026}"), ids::MENU_PEN_ADVICE);
    let rebuild = menu_button(|| tr!("Rebuild\u{2026}"), ids::MENU_REBUILD);
    let overshoot = menu_button(
        || tr!("Overshoot and Ink Traps\u{2026}"),
        ids::MENU_OVERSHOOT,
    );
    let join_check = menu_button(|| tr!("Join Check\u{2026}"), ids::MENU_JOIN_CHECK);
    let hint_check = menu_button(|| tr!("Hinting Check\u{2026}"), ids::MENU_HINT_CHECK);
    // A state that the font is in, so a check item: ticked while letters join.
    let join_letters = gtk::CheckButton::new();
    crate::captions::caption(&join_letters, crate::captions::Place::ButtonLabel, || {
        tr!("Join Letters")
    });
    identify(&join_letters, ids::MENU_JOIN_LETTERS);
    // A state too: ticked while the letters vary.
    let natural_variation = gtk::CheckButton::new();
    crate::captions::caption(
        &natural_variation,
        crate::captions::Place::ButtonLabel,
        || tr!("Natural Variation"),
    );
    identify(&natural_variation, ids::MENU_NATURAL_VARIATION);
    // States too: ticked while the font is set vertically, and while it
    // carries proportional advances.
    let vertical_text = gtk::CheckButton::new();
    crate::captions::caption(&vertical_text, crate::captions::Place::ButtonLabel, || {
        tr!("Vertical Text")
    });
    identify(&vertical_text, ids::MENU_VERTICAL_TEXT);
    let proportional = gtk::CheckButton::new();
    crate::captions::caption(&proportional, crate::captions::Place::ButtonLabel, || {
        tr!("Proportional Advances")
    });
    identify(&proportional, ids::MENU_PROPORTIONAL);
    let add_template = menu_button(
        || tr!("Add Glyphs from Template\u{2026}"),
        ids::MENU_ADD_TEMPLATE,
    );
    let advance = menu_button(|| tr!("Advance\u{2026}"), ids::MENU_GLYPH_ADVANCE);
    let sidebearings = menu_button(|| tr!("Sidebearings\u{2026}"), ids::MENU_GLYPH_SIDEBEARINGS);
    let transform = menu_button(|| tr!("Transform\u{2026}"), ids::MENU_GLYPH_TRANSFORM);
    let aperture = menu_button(|| tr!("Aperture\u{2026}"), ids::MENU_GLYPH_APERTURE);
    let glyph_marks = menu_button(|| tr!("Marks in Glyph\u{2026}"), ids::MENU_GLYPH_MARKS);
    let glyph_parts = menu_button(|| tr!("Parts in Glyph\u{2026}"), ids::MENU_GLYPH_PARTS);
    let glyph_structure = menu_button(
        || tr!("Compose from Structure\u{2026}"),
        ids::MENU_GLYPH_STRUCTURE,
    );
    let link_lookalikes = menu_button(|| tr!("Link Look-alikes"), ids::MENU_LINK_LOOKALIKES);
    // A state of the font too: ticked while every ideograph is drawn with
    // one pen.
    let one_pen = gtk::CheckButton::new();
    crate::captions::caption(&one_pen, crate::captions::Place::ButtonLabel, || {
        tr!("One Pen for Ideographs")
    });
    identify(&one_pen, ids::MENU_ONE_PEN);
    let even_colour = menu_button(|| tr!("Even the Colour"), ids::MENU_EVEN_COLOUR);
    let even_letters = menu_button(|| tr!("Even the Letters"), ids::MENU_EVEN_LETTERS);
    let balance = menu_button(|| tr!("Balance the Set"), ids::MENU_BALANCE);
    let compose_han = menu_button(|| tr!("Compose Han\u{2026}"), ids::MENU_COMPOSE_HAN);
    let compose_stale = menu_button(
        || tr!("Lay Out Stale Han Characters"),
        ids::MENU_COMPOSE_STALE,
    );
    compose_stale.set_tooltip_text(Some(tr!(
        "Lay out again, from the structures that they keep, the composed Han characters that an older layout rule laid out"
    )));
    let add_code_ligatures =
        menu_button(|| tr!("Add Code Ligatures"), ids::MENU_ADD_CODE_LIGATURES);
    // The commands that have no control of their own, in one dialog.
    let more_commands = menu_button(|| tr!("More Commands\u{2026}"), ids::MENU_MORE_COMMANDS);
    let font_marks = menu_button(|| tr!("Marks\u{2026}"), ids::MENU_FONT_MARKS);
    let kerning_groups = menu_button(|| tr!("Kerning Groups\u{2026}"), ids::MENU_KERNING_GROUPS);
    let kerning_pairs = menu_button(|| tr!("Kerning Pairs\u{2026}"), ids::MENU_KERNING_PAIRS);
    let notes = menu_button(|| tr!("Notes\u{2026}"), ids::MENU_NOTES);
    let history = menu_button(|| tr!("History\u{2026}"), ids::MENU_HISTORY);
    let shortcuts_item = menu_button(|| tr!("Keyboard Shortcuts"), ids::MENU_SHORTCUTS);
    let unicodes = menu_button(|| tr!("Unicode\u{2026}"), ids::MENU_GLYPH_UNICODES);
    let anchors = menu_button(|| tr!("Anchors\u{2026}"), ids::MENU_GLYPH_ANCHORS);
    let shaping = menu_button(|| tr!("Shaping\u{2026}"), ids::MENU_GLYPH_SHAPING);
    let reordering = menu_button(|| tr!("Reordering\u{2026}"), ids::MENU_GLYPH_REORDERING);
    let make_alternate = menu_button(|| tr!("Make Alternate\u{2026}"), ids::MENU_GLYPH_ALTERNATE);
    let copy_glyph = menu_button(|| tr!("Copy From Font\u{2026}"), ids::MENU_GLYPH_COPY);
    let kern_set = menu_button(|| tr!("Set Kern Pair\u{2026}"), ids::MENU_KERN_SET);
    let recent_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    identify(&recent_box, ids::MENU_OPEN_RECENT);
    crate::captions::caption(&recent_box, crate::captions::Place::Name, || {
        tr!("Open Recent")
    });
    let clear_recent = menu_button(|| tr!("Clear Recent"), ids::MENU_CLEAR_RECENT);
    let undo = menu_button(|| tr!("Undo"), ids::MENU_UNDO);
    let redo = menu_button(|| tr!("Redo"), ids::MENU_REDO);
    let preferences = menu_button(|| tr!("Preferences"), ids::MENU_SETTINGS);
    let about = menu_button(|| tr!("About Loveletter"), ids::MENU_ABOUT);
    let quit = menu_button(|| tr!("Quit"), ids::MENU_QUIT);
    undo.set_sensitive(false);
    redo.set_sensitive(false);
    let menu_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    menu_box.append(&new_font);
    menu_box.append(&open);
    menu_box.append(&import_font);
    menu_box.append(&recent_box);
    menu_box.append(&clear_recent);
    menu_box.append(&import_letters);
    menu_box.append(&export);
    menu_box.append(&web_specimen);
    menu_box.append(&release_web);
    menu_box.append(&sample_phrases);
    menu_box.append(&print_sample);
    menu_box.append(&rebuild);
    menu_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    menu_box.append(&masters);
    menu_box.append(&compare);
    menu_box.append(&compare_chars);
    menu_box.append(&compare_text);
    menu_box.append(&blind_reading);
    menu_box.append(&check);
    menu_box.append(&proof);
    menu_box.append(&metrics);
    menu_box.append(&rename);
    menu_box.append(&add_style);
    menu_box.append(&remove_style);
    menu_box.append(&compose);
    menu_box.append(&add_features);
    menu_box.append(&font_marks);
    menu_box.append(&kerning_groups);
    menu_box.append(&kerning_pairs);
    menu_box.append(&monospace);
    menu_box.append(&overshoot);
    menu_box.append(&pen_advice);
    menu_box.append(&join_letters);
    menu_box.append(&natural_variation);
    menu_box.append(&vertical_text);
    menu_box.append(&proportional);
    menu_box.append(&join_check);
    menu_box.append(&hint_check);
    menu_box.append(&add_template);
    menu_box.append(&link_lookalikes);
    menu_box.append(&one_pen);
    menu_box.append(&even_colour);
    menu_box.append(&even_letters);
    menu_box.append(&balance);
    menu_box.append(&compose_han);
    menu_box.append(&compose_stale);
    menu_box.append(&add_code_ligatures);
    menu_box.append(&apply_suggestion);
    menu_box.append(&auto_kern);
    menu_box.append(&kern_voice);
    menu_box.append(&reference_fonts);
    menu_box.append(&auto_kern_words);
    menu_box.append(&auto_kern_vertical);
    menu_box.append(&stop_auto_kern);
    menu_box.append(&kerning_check);
    menu_box.append(&spacing);
    menu_box.append(&space_font);
    menu_box.append(&redraw_font);
    menu_box.append(&kern_set);
    menu_box.append(&copy_briefing);
    menu_box.append(&more_commands);
    menu_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    menu_box.append(&new_glyph);
    menu_box.append(&delete_glyph);
    menu_box.append(&derive_glyph);
    menu_box.append(&derive_all);
    menu_box.append(&redraw_ligature);
    menu_box.append(&absorb_overrides);
    menu_box.append(&fit_skeleton);
    menu_box.append(&left_form);
    menu_box.append(&wide_form);
    menu_box.append(&add_flourish);
    menu_box.append(&remove_flourish);
    menu_box.append(&advance);
    menu_box.append(&sidebearings);
    menu_box.append(&transform);
    menu_box.append(&aperture);
    menu_box.append(&glyph_marks);
    menu_box.append(&glyph_parts);
    menu_box.append(&glyph_structure);
    menu_box.append(&notes);
    menu_box.append(&history);
    menu_box.append(&unicodes);
    menu_box.append(&anchors);
    menu_box.append(&shaping);
    menu_box.append(&reordering);
    menu_box.append(&make_alternate);
    menu_box.append(&copy_glyph);
    menu_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    menu_box.append(&undo);
    menu_box.append(&redo);
    menu_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    menu_box.append(&preferences);
    // Keyboard Shortcuts stands between Preferences and About, where the
    // GNOME guidelines put it in a primary menu.
    menu_box.append(&shortcuts_item);
    menu_box.append(&about);
    menu_box.append(&quit);
    // The menu holds every operation that the command line has, so it is
    // taller than the room under the button on a small screen or a low
    // window. GTK silently closes a popover whose content cannot shrink the
    // moment it does not fit, and the menu never opens. Inside a scrolled
    // window, the menu takes its natural height where there is room and
    // scrolls where there is not.
    let menu_scroll = gtk::ScrolledWindow::builder()
        .child(&menu_box)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .propagate_natural_width(true)
        .build();
    let popover = gtk::Popover::builder().child(&menu_scroll).build();
    popover.add_css_class("menu");
    close_on_press(&menu_box, &popover);

    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .popover(&popover)
        .build();
    crate::captions::caption(&menu_button, crate::captions::Place::Tooltip, || {
        tr!("Main menu")
    });
    crate::captions::caption(&menu_button, crate::captions::Place::Name, || {
        tr!("Main menu")
    });
    identify(&menu_button, ids::MENU_PRIMARY);

    let header = adw::HeaderBar::new();
    header.pack_end(&menu_button);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&strip);
    content.append(&preview);
    content.append(&scroll);
    content.append(&status_row);
    let preview_place = crate::preview_place::PreviewPlace::new(
        &content,
        &strip,
        &preview,
        &preview_vertical_pairs,
        preview_scene.clone(),
    );
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(preview_place.widget()));
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&toasts));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(ids::APP_NAME)
        .default_width(720)
        .default_height(480)
        .content(&toolbar)
        .build();
    identify(&window, ids::WINDOW_MAIN);

    // A cell that comes into view is filled from the font as it is now.
    let shell_for_cells: Rc<RefCell<std::rc::Weak<Shell>>> = Rc::default();
    {
        let shell_for_cells = shell_for_cells.clone();
        cells.connect_bind(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let (Some(cell), Some(spec)) = (
                item.child().and_downcast::<gtk::Box>(),
                item.item().and_downcast::<gtk::glib::BoxedAnyObject>(),
            ) else {
                return;
            };
            let Some(shell) = shell_for_cells.borrow().upgrade() else {
                return;
            };
            let Ok(guard) = shell.session.try_borrow() else {
                return;
            };
            let Some(session) = guard.as_ref() else {
                return;
            };
            let spec = spec.borrow::<GridCellSpec>();
            crate::grid::fill_cell(&cell, &spec.content(session.font()));
        });
    }
    let shell = Rc::new_cyclic(|weak: &std::rc::Weak<Shell>| Shell {
        window: window.clone(),
        status,
        score,
        score_pending: RefCell::new(None),
        score_dirty: std::cell::Cell::new(false),
        printing: std::cell::Cell::new(false),
        last_score: RefCell::new(None),
        last_change,
        popover: popover.clone(),
        recent_box,
        clear_recent: clear_recent.clone(),
        undo: undo.clone(),
        redo: redo.clone(),
        stop_auto_kern: stop_auto_kern.clone(),
        redraw_ligature: redraw_ligature.clone(),
        absorb_overrides: absorb_overrides.clone(),
        fit_skeleton: fit_skeleton.clone(),
        left_form: left_form.clone(),
        wide_form: wide_form.clone(),
        add_flourish: add_flourish.clone(),
        remove_flourish: remove_flourish.clone(),
        join_letters: join_letters.clone(),
        join_dialog: RefCell::new(None),
        join_task: RefCell::new(None),
        join_readiness: RefCell::new(None),
        even_dialog: RefCell::new(None),
        even_task: RefCell::new(None),
        fix_task: RefCell::new(None),
        release_task: RefCell::new(None),
        release_rows: RefCell::new(Vec::new()),
        compare_chars: RefCell::new(None),
        compare_chars_task: RefCell::new(None),
        compare_text: RefCell::new(None),
        compare_text_task: RefCell::new(None),
        compare_text_picture: RefCell::new(None),
        compare_text_again: std::cell::Cell::new(false),
        reading: RefCell::new(None),
        reading_task: RefCell::new(None),
        reading_scores: std::cell::Cell::new(false),
        reading_folder: RefCell::new(None),
        reading_stop: RefCell::new(None),
        reading_progress: RefCell::new(None),
        toasts: toasts.clone(),
        check_rows: RefCell::new(Vec::new()),
        balance_dialog: RefCell::new(None),
        balance_task: RefCell::new(None),
        compose_stale_dialog: RefCell::new(None),
        compose_stale_task: RefCell::new(None),
        auto_kern_dialog: RefCell::new(None),
        auto_kern_task: RefCell::new(None),
        compose_han_dialog: RefCell::new(None),
        compose_han_task: RefCell::new(None),
        pen_task: RefCell::new(None),
        pen_writing: RefCell::new(None),
        quit_after_write: std::cell::Cell::new(false),
        natural_variation: natural_variation.clone(),
        vertical_text: vertical_text.clone(),
        proportional: proportional.clone(),
        one_pen: one_pen.clone(),
        even_colour: even_colour.clone(),
        auto_kern_vertical: auto_kern_vertical.clone(),
        auto_kern_vertical_task: RefCell::new(None),
        preview_vertical_pairs: preview_vertical_pairs.clone(),
        kerning_check: RefCell::new(None),
        undo_target: std::cell::Cell::new(None),
        redo_target: std::cell::Cell::new(None),
        grid,
        grid_store,
        cell_menu,
        grid_cells: RefCell::new(Vec::new()),
        preview_text: preview_text.clone(),
        editor_field: editor_field.clone(),
        editor: RefCell::new(None),
        settings: RefCell::new(None),
        boxes: RefCell::new(None),
        editor_filling: std::cell::Cell::new(false),
        preview,
        preview_scene,
        preview_master: preview_master.clone(),
        style_switch: style_switch.clone(),
        style_only: style_only.clone(),
        edit_scope: edit_scope.clone(),
        style_names: style_names.clone(),
        style_filling: std::cell::Cell::new(false),
        master_names,
        axis_sliders: {
            let weak_axes = weak.clone();
            crate::preview::AxisSliders::new(move || {
                if let Some(shell) = weak_axes.upgrade() {
                    shell.update_preview();
                }
            })
        },
        session: RefCell::new(None),
        this: RefCell::new(std::rc::Weak::new()),
        last_folder: RefCell::new(None),
        check: RefCell::new(None),
        join_check: RefCell::new(None),
        notes: RefCell::new(None),
        history: RefCell::new(None),
        pairs: RefCell::new(None),
        check_job: RefCell::new(loveletter_font::CheckJob::new()),
        proof: RefCell::new(None),
        proof_job: RefCell::new(loveletter_render::ProofJob::default()),
        features_button: features_button.clone(),
        features_list,
        preview_vertical: preview_vertical.clone(),
        preview_place,
        preview_features: RefCell::new(std::collections::HashMap::new()),
        later_edits: RefCell::new(std::collections::VecDeque::new()),
        status_before_wait: RefCell::new(None),
        landed_rekern: std::cell::Cell::new(None),
    });
    *shell.this.borrow_mut() = Rc::downgrade(&shell);
    *shell_for_cells.borrow_mut() = Rc::downgrade(&shell);
    let shell_for_features = shell.clone();
    features_popover.connect_show(move |_| shell_for_features.fill_preview_features());
    let shell_for_vertical = shell.clone();
    preview_vertical.connect_toggled(move |b| {
        // The column is drawn first, so that the pane can fit it.
        shell_for_vertical.update_preview();
        shell_for_vertical.preview_place.show_column(b.is_active());
    });
    // The sliders slot into the preview strip, below the text row.
    strip.append(&shell.axis_sliders.widget());
    let shell_for_preview = shell.clone();
    preview_text.connect_changed(move |_| shell_for_preview.update_preview());
    let shell_for_master = shell.clone();
    preview_master.connect_selected_notify(move |_| shell_for_master.update_preview());
    let shell_for_style = shell.clone();
    style_switch.connect_selected_notify(move |_| shell_for_style.switch_style());
    let shell_for_only = shell.clone();
    style_only.connect_toggled(move |b| shell_for_only.main_style_only(b.is_active()));
    let shell_for_masters = shell.clone();
    masters.connect_clicked(move |_| {
        shell_for_masters.popover.popdown();
        crate::masters::show(shell_for_masters.clone());
    });
    let shell_for_compare = shell.clone();
    compare.connect_clicked(move |_| {
        shell_for_compare.popover.popdown();
        crate::compare::show(shell_for_compare.clone());
    });
    let shell_for_compare_chars = shell.clone();
    compare_chars.connect_clicked(move |_| {
        shell_for_compare_chars.popover.popdown();
        crate::compare_chars::show(shell_for_compare_chars.clone());
    });
    let shell_for_reading = shell.clone();
    blind_reading.connect_clicked(move |_| {
        shell_for_reading.popover.popdown();
        crate::reading::show(shell_for_reading.clone());
    });
    let shell_for_compare_text = shell.clone();
    compare_text.connect_clicked(move |_| {
        shell_for_compare_text.popover.popdown();
        crate::compare_text::show(shell_for_compare_text.clone());
    });
    let shell_for_notes = shell.clone();
    notes.connect_clicked(move |_| {
        shell_for_notes.popover.popdown();
        crate::notes::show(shell_for_notes.clone());
    });
    let shell_for_history = shell.clone();
    history.connect_clicked(move |_| {
        shell_for_history.popover.popdown();
        crate::history::show(shell_for_history.clone());
    });
    let shell_for_shortcuts = shell.clone();
    shortcuts_item.connect_clicked(move |_| {
        shell_for_shortcuts.popover.popdown();
        crate::shortcuts::show(&shell_for_shortcuts);
    });
    let shell_for_check = shell.clone();
    check.connect_clicked(move |_| {
        shell_for_check.popover.popdown();
        crate::check::show(shell_for_check.clone());
    });
    let shell_for_proof = shell.clone();
    proof.connect_clicked(move |_| {
        shell_for_proof.popover.popdown();
        crate::proof::show(shell_for_proof.clone());
    });
    let shell_for_hint_check = shell.clone();
    hint_check.connect_clicked(move |_| {
        shell_for_hint_check.popover.popdown();
        crate::hint_check::show(shell_for_hint_check.clone());
    });
    let shell_for_join_check = shell.clone();
    join_check.connect_clicked(move |_| {
        shell_for_join_check.popover.popdown();
        crate::join_check::show(shell_for_join_check.clone());
    });
    let shell_for_edit = shell.clone();
    edit_button.connect_clicked(move |_| {
        let name = shell_for_edit.editor_field.text().to_string();
        shell_for_edit.open_editor(name.trim());
    });
    shell.catch_up_before_input(&shell.window);
    say_when_active(&shell.window);
    let shell_for_tick = shell.clone();
    let last_tick = std::cell::Cell::new(None::<std::time::Instant>);
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
        let began = std::time::Instant::now();
        // A tick that comes late means that the main thread was held
        // elsewhere: in a handler, or in a wait. Nothing else would say so,
        // and a screen reader then gets no answer either (item 559).
        if let Some(last) = last_tick.replace(Some(began)) {
            say_late_tick(began.duration_since(last));
        }
        shell_for_tick.follow_language();
        shell_for_tick.tick();
        say_long_tick(began.elapsed());
        gtk::glib::ControlFlow::Continue
    });

    let shell_for_quit = shell.clone();
    quit.connect_clicked(move |_| shell_for_quit.quit());
    let shell_for_new = shell.clone();
    new_font.connect_clicked(move |_| {
        shell_for_new.popdown_menu();
        crate::new_font::show(shell_for_new.clone());
    });

    let shell_for_open = shell.clone();
    open.connect_clicked(move |_| shell_for_open.choose_font_to_open());
    let shell_for_suggest = shell.clone();
    apply_suggestion.connect_clicked(move |_| shell_for_suggest.apply_suggestion());
    let shell_for_kern = shell.clone();
    auto_kern.connect_clicked(move |_| shell_for_kern.auto_kern());
    let shell_for_kern_words = shell.clone();
    auto_kern_words.connect_clicked(move |_| shell_for_kern_words.auto_kern_words());
    let shell_for_stop_kern = shell.clone();
    stop_auto_kern.connect_clicked(move |_| shell_for_stop_kern.stop_auto_kern());
    let shell_for_join = shell.clone();
    join_letters.connect_toggled(move |check| shell_for_join.set_joining(check.is_active()));
    let shell_for_variation = shell.clone();
    natural_variation.connect_toggled(move |check| {
        crate::natural_variation::set(&shell_for_variation, check.is_active())
    });
    let shell_for_vertical_text = shell.clone();
    vertical_text
        .connect_toggled(move |check| shell_for_vertical_text.set_vertical_text(check.is_active()));
    let shell_for_proportional = shell.clone();
    proportional
        .connect_toggled(move |check| shell_for_proportional.set_proportional(check.is_active()));
    let shell_for_one_pen = shell.clone();
    one_pen.connect_toggled(move |check| shell_for_one_pen.set_one_pen(check.is_active()));
    let shell_for_kern_vertical = shell.clone();
    auto_kern_vertical.connect_clicked(move |_| shell_for_kern_vertical.auto_kern_vertical());
    let shell_for_kerning_check = shell.clone();
    kerning_check.connect_clicked(move |_| {
        shell_for_kerning_check.popover.popdown();
        crate::kerning_check::show(shell_for_kerning_check.clone());
    });
    let shell_for_spacing = shell.clone();
    spacing.connect_clicked(move |_| {
        shell_for_spacing.popdown_menu();
        shell_for_spacing.show_spacing();
    });
    let shell_for_space_font = shell.clone();
    space_font.connect_clicked(move |_| {
        shell_for_space_font.popdown_menu();
        shell_for_space_font.space_font();
    });
    let shell_for_redraw = shell.clone();
    redraw_font.connect_clicked(move |_| {
        shell_for_redraw.popdown_menu();
        shell_for_redraw.redraw_font();
    });
    let shell_for_briefing = shell.clone();
    copy_briefing.connect_clicked(move |_| shell_for_briefing.copy_briefing());
    // A right-click on a cell opens the grid's menu over it.
    let right_click = gtk::GestureClick::new();
    right_click.set_button(3);
    let shell_for_cell_menu = shell.clone();
    right_click.connect_pressed(move |_, _, x, y| shell_for_cell_menu.show_cell_menu(x, y));
    shell.grid.add_controller(right_click);
    let shell_for_new_glyph = shell.clone();
    new_glyph.connect_clicked(move |_| {
        shell_for_new_glyph.popdown_menu();
        shell_for_new_glyph.new_glyph();
    });
    let shell_for_delete = shell.clone();
    delete_glyph.connect_clicked(move |_| shell_for_delete.delete_field_glyph());
    let shell_for_derive = shell.clone();
    derive_glyph.connect_clicked(move |_| shell_for_derive.derive_field_glyph());
    let shell_for_redraw = shell.clone();
    redraw_ligature.connect_clicked(move |_| shell_for_redraw.redraw_field_ligature());
    let shell_for_absorb = shell.clone();
    absorb_overrides.connect_clicked(move |_| shell_for_absorb.absorb_field_corrections());
    let shell_for_fit = shell.clone();
    fit_skeleton.connect_clicked(move |_| shell_for_fit.fit_field_skeleton());
    // The item follows the field: it is offered as soon as the field names a
    // ligature.
    let shell_for_field = shell.clone();
    shell
        .editor_field
        .connect_changed(move |_| shell_for_field.offer_redraw_ligature());
    let shell_for_left_form = shell.clone();
    left_form.connect_clicked(move |_| {
        shell_for_left_form.popdown_menu();
        shell_for_left_form.draw_field_left_form();
    });
    let shell_for_wide_form = shell.clone();
    wide_form.connect_clicked(move |_| {
        shell_for_wide_form.popdown_menu();
        shell_for_wide_form.draw_field_wide_form();
    });
    let shell_for_add_flourish = shell.clone();
    add_flourish.connect_clicked(move |_| {
        shell_for_add_flourish.popdown_menu();
        shell_for_add_flourish.flourish_field_glyph(false);
    });
    let shell_for_remove_flourish = shell.clone();
    remove_flourish.connect_clicked(move |_| {
        shell_for_remove_flourish.popdown_menu();
        shell_for_remove_flourish.flourish_field_glyph(true);
    });
    let shell_for_derive_all = shell.clone();
    derive_all.connect_clicked(move |_| shell_for_derive_all.derive_all_glyphs());
    let shell_for_metrics = shell.clone();
    metrics.connect_clicked(move |_| {
        shell_for_metrics.popover.popdown();
        crate::metrics::show(shell_for_metrics.clone());
    });
    let shell_for_rename = shell.clone();
    rename.connect_clicked(move |_| {
        shell_for_rename.popover.popdown();
        crate::rename::show(shell_for_rename.clone());
    });
    let shell_for_add_style = shell.clone();
    add_style.connect_clicked(move |_| {
        shell_for_add_style.popover.popdown();
        crate::add_style::show(shell_for_add_style.clone());
    });
    let shell_for_remove_style = shell.clone();
    remove_style.connect_clicked(move |_| {
        shell_for_remove_style.popover.popdown();
        shell_for_remove_style.ask_remove_style();
    });
    let shell_for_compose = shell.clone();
    compose.connect_clicked(move |_| {
        shell_for_compose.popover.popdown();
        crate::compose_ligatures::show(shell_for_compose.clone());
    });
    let shell_for_copy = shell.clone();
    copy_glyph.connect_clicked(move |_| {
        shell_for_copy.popover.popdown();
        crate::glyph_copy::show(shell_for_copy.clone());
    });
    let shell_for_import = shell.clone();
    import_font.connect_clicked(move |_| {
        shell_for_import.popover.popdown();
        crate::import_font::show(shell_for_import.clone());
    });
    let shell_for_voice = shell.clone();
    kern_voice.connect_clicked(move |_| {
        shell_for_voice.popover.popdown();
        crate::kern_voice::show(shell_for_voice.clone());
    });
    let shell_for_references = shell.clone();
    reference_fonts.connect_clicked(move |_| {
        shell_for_references.popover.popdown();
        crate::references::show(shell_for_references.clone());
    });
    let shell_for_monospace = shell.clone();
    monospace.connect_clicked(move |_| {
        shell_for_monospace.popover.popdown();
        crate::monospace::show(shell_for_monospace.clone());
    });
    let shell_for_pen_advice = shell.clone();
    pen_advice.connect_clicked(move |_| {
        shell_for_pen_advice.popover.popdown();
        let window = shell_for_pen_advice.window.clone();
        crate::pen_advice::show(shell_for_pen_advice.clone(), &window);
    });
    let shell_for_rebuild = shell.clone();
    rebuild.connect_clicked(move |_| {
        shell_for_rebuild.popover.popdown();
        crate::rebuild::show(shell_for_rebuild.clone());
    });
    let shell_for_overshoot = shell.clone();
    overshoot.connect_clicked(move |_| {
        shell_for_overshoot.popover.popdown();
        crate::overshoot::show(shell_for_overshoot.clone());
    });
    let shell_for_add_template = shell.clone();
    add_template.connect_clicked(move |_| {
        shell_for_add_template.popover.popdown();
        crate::add_template::show(shell_for_add_template.clone());
    });
    let shell_for_more_commands = shell.clone();
    more_commands.connect_clicked(move |_| {
        shell_for_more_commands.popover.popdown();
        crate::command_sheet::show(shell_for_more_commands.clone());
    });
    let shell_for_advance = shell.clone();
    advance.connect_clicked(move |_| {
        shell_for_advance.popover.popdown();
        crate::advance::show(shell_for_advance.clone());
    });
    let shell_for_marks = shell.clone();
    font_marks.connect_clicked(move |_| {
        shell_for_marks.popover.popdown();
        crate::marks::show(shell_for_marks.clone());
    });
    let shell_for_groups = shell.clone();
    kerning_groups.connect_clicked(move |_| {
        shell_for_groups.popover.popdown();
        crate::groups::show(shell_for_groups.clone());
    });
    let shell_for_pairs = shell.clone();
    kerning_pairs.connect_clicked(move |_| {
        shell_for_pairs.popover.popdown();
        crate::kerning_pairs::show(shell_for_pairs.clone());
    });
    let shell_for_parts = shell.clone();
    glyph_parts.connect_clicked(move |_| {
        shell_for_parts.popover.popdown();
        crate::parts::show(shell_for_parts.clone());
    });
    let shell_for_structure = shell.clone();
    glyph_structure.connect_clicked(move |_| {
        shell_for_structure.popover.popdown();
        crate::compose_structure::show(shell_for_structure.clone());
    });
    let shell_for_code_ligatures = shell.clone();
    add_code_ligatures.connect_clicked(move |_| {
        shell_for_code_ligatures.popover.popdown();
        crate::code_ligatures::add(&shell_for_code_ligatures);
    });
    let shell_for_look_alikes = shell.clone();
    link_lookalikes.connect_clicked(move |_| {
        shell_for_look_alikes.popover.popdown();
        crate::parts::link_look_alikes(&shell_for_look_alikes);
    });
    let shell_for_compose_han = shell.clone();
    compose_han.connect_clicked(move |_| {
        shell_for_compose_han.popover.popdown();
        crate::compose_han::show(&shell_for_compose_han);
    });
    let shell_for_even = shell.clone();
    let shell_for_even_letters = shell.clone();
    even_letters.connect_clicked(move |_| {
        shell_for_even_letters.popover.popdown();
        shell_for_even_letters.even_letters();
    });
    even_colour.connect_clicked(move |_| {
        shell_for_even.popover.popdown();
        shell_for_even.even_colour();
    });
    let shell_for_balance = shell.clone();
    balance.connect_clicked(move |_| {
        shell_for_balance.popover.popdown();
        shell_for_balance.balance_set();
    });
    let shell_for_stale = shell.clone();
    compose_stale.connect_clicked(move |_| {
        shell_for_stale.popover.popdown();
        shell_for_stale.compose_stale();
    });
    let shell_for_placements = shell.clone();
    glyph_marks.connect_clicked(move |_| {
        shell_for_placements.popover.popdown();
        crate::placements::show(shell_for_placements.clone());
    });
    let shell_for_aperture = shell.clone();
    aperture.connect_clicked(move |_| {
        shell_for_aperture.popover.popdown();
        crate::aperture::show(shell_for_aperture.clone());
    });
    let shell_for_sidebearings = shell.clone();
    sidebearings.connect_clicked(move |_| {
        shell_for_sidebearings.popover.popdown();
        crate::sidebearings::show(shell_for_sidebearings.clone());
    });
    let shell_for_transform = shell.clone();
    transform.connect_clicked(move |_| {
        shell_for_transform.popover.popdown();
        crate::transform::show(shell_for_transform.clone());
    });
    let shell_for_unicodes = shell.clone();
    unicodes.connect_clicked(move |_| {
        shell_for_unicodes.popover.popdown();
        crate::unicodes::show(shell_for_unicodes.clone());
    });
    let shell_for_anchors = shell.clone();
    anchors.connect_clicked(move |_| {
        shell_for_anchors.popover.popdown();
        crate::anchors::show(shell_for_anchors.clone());
    });
    let shell_for_shaping = shell.clone();
    shaping.connect_clicked(move |_| {
        shell_for_shaping.popover.popdown();
        crate::shaping::show(shell_for_shaping.clone());
    });
    let shell_for_reordering = shell.clone();
    reordering.connect_clicked(move |_| {
        shell_for_reordering.popover.popdown();
        crate::reordering::show(shell_for_reordering.clone());
    });
    let shell_for_add_features = shell.clone();
    add_features.connect_clicked(move |_| {
        shell_for_add_features.popover.popdown();
        crate::add_features::show(shell_for_add_features.clone());
    });
    let shell_for_alternate = shell.clone();
    make_alternate.connect_clicked(move |_| {
        shell_for_alternate.popover.popdown();
        crate::alternate::show(shell_for_alternate.clone());
    });
    let shell_for_kern = shell.clone();
    kern_set.connect_clicked(move |_| {
        shell_for_kern.popover.popdown();
        crate::kern::show(shell_for_kern.clone());
    });
    let shell_for_export = shell.clone();
    export.connect_clicked(move |_| {
        shell_for_export.popover.popdown();
        crate::export::show(shell_for_export.clone());
    });
    let shell_for_web_specimen = shell.clone();
    web_specimen.connect_clicked(move |_| {
        shell_for_web_specimen.popover.popdown();
        crate::web_specimen::show(shell_for_web_specimen.clone());
    });
    let shell_for_release_web = shell.clone();
    release_web.connect_clicked(move |_| {
        shell_for_release_web.popover.popdown();
        crate::release_web::show(shell_for_release_web.clone());
    });
    let shell_for_sample_phrases = shell.clone();
    sample_phrases.connect_clicked(move |_| {
        shell_for_sample_phrases.popover.popdown();
        crate::print_sample::show_phrases(shell_for_sample_phrases.clone());
    });
    let shell_for_print_sample = shell.clone();
    print_sample.connect_clicked(move |_| {
        shell_for_print_sample.popover.popdown();
        crate::print_sample::print(shell_for_print_sample.clone());
    });
    // Ctrl+P, the standard Print shortcut.
    let print_action = gtk::gio::SimpleAction::new("printSample", None);
    let shell_for_print_action = shell.clone();
    print_action
        .connect_activate(move |_, _| crate::print_sample::print(shell_for_print_action.clone()));
    app.add_action(&print_action);
    app.set_accels_for_action("app.printSample", &["<Primary>p"]);
    let shell_for_letters = shell.clone();
    import_letters.connect_clicked(move |_| {
        shell_for_letters.popover.popdown();
        crate::boxes::show(&shell_for_letters);
    });
    let import_letters_action = gtk::gio::SimpleAction::new("importLetters", None);
    let shell_for_letters_action = shell.clone();
    import_letters_action
        .connect_activate(move |_, _| crate::boxes::show(&shell_for_letters_action));
    app.add_action(&import_letters_action);
    app.set_accels_for_action("app.importLetters", &["<Primary><Shift>i"]);

    let shell_for_preferences = shell.clone();
    preferences.connect_clicked(move |_| {
        shell_for_preferences.popdown_menu();
        shell_for_preferences.show_settings();
    });
    let preferences_action = gtk::gio::SimpleAction::new("preferences", None);
    let shell_for_preferences_action = shell.clone();
    preferences_action.connect_activate(move |_, _| shell_for_preferences_action.show_settings());
    app.add_action(&preferences_action);
    app.set_accels_for_action("app.preferences", &["<Primary>comma"]);

    let shell_for_about = shell.clone();
    about.connect_clicked(move |_| {
        shell_for_about.popdown_menu();
        crate::about::show(&shell_for_about);
    });

    let export_action = gtk::gio::SimpleAction::new("export", None);
    let shell_for_export_action = shell.clone();
    export_action
        .connect_activate(move |_, _| crate::export::show(shell_for_export_action.clone()));
    app.add_action(&export_action);
    app.set_accels_for_action("app.export", &["<Primary>e"]);
    // Ctrl+Alt+N: a note is how a person steers the agent.
    let notes_action = gtk::gio::SimpleAction::new("notes", None);
    let shell_for_notes_action = shell.clone();
    notes_action.connect_activate(move |_, _| crate::notes::show(shell_for_notes_action.clone()));
    app.add_action(&notes_action);
    app.set_accels_for_action("app.notes", &["<Primary><Alt>n"]);
    // Ctrl+H: what the agent did, as GNOME Web shows its history.
    let history_action = gtk::gio::SimpleAction::new("history", None);
    let shell_for_history_action = shell.clone();
    history_action
        .connect_activate(move |_, _| crate::history::show(shell_for_history_action.clone()));
    app.add_action(&history_action);
    app.set_accels_for_action("app.history", &["<Primary>h"]);
    let check_action = gtk::gio::SimpleAction::new("check", None);
    let shell_for_check_action = shell.clone();
    check_action.connect_activate(move |_, _| crate::check::show(shell_for_check_action.clone()));
    app.add_action(&check_action);
    app.set_accels_for_action("app.check", &["<Primary><Shift>k"]);
    let proof_action = gtk::gio::SimpleAction::new("proof", None);
    let shell_for_proof_action = shell.clone();
    proof_action.connect_activate(move |_, _| crate::proof::show(shell_for_proof_action.clone()));
    app.add_action(&proof_action);
    app.set_accels_for_action("app.proof", &["<Primary><Alt>p"]);
    // Ctrl+Alt+C: Compare Text, beside Proof's Ctrl+Alt+P.
    let compare_text_action = gtk::gio::SimpleAction::new("compareText", None);
    let shell_for_compare_text_action = shell.clone();
    compare_text_action.connect_activate(move |_, _| {
        crate::compare_text::show(shell_for_compare_text_action.clone());
    });
    app.add_action(&compare_text_action);
    app.set_accels_for_action("app.compareText", &["<Primary><Alt>c"]);
    // Ctrl+? opens the shortcuts page, as it does in GNOME's own apps.
    let shortcuts_action = gtk::gio::SimpleAction::new("shortcuts", None);
    let shell_for_shortcuts_action = shell.clone();
    shortcuts_action.connect_activate(move |_, _| {
        crate::shortcuts::show(&shell_for_shortcuts_action);
    });
    app.add_action(&shortcuts_action);
    app.set_accels_for_action("app.shortcuts", &["<Primary>question"]);
    let shell_for_clear = shell.clone();
    clear_recent.connect_clicked(move |_| {
        if let Err(e) = RecentFonts::update(|r| r.clear()) {
            shell_for_clear.set_status(&plain_error(tr!("Could not clear the recent list"), &e));
        }
        shell_for_clear.rebuild_recent();
    });
    let open_action = gtk::gio::SimpleAction::new("open", None);
    let shell_for_open_action = shell.clone();
    open_action.connect_activate(move |_, _| shell_for_open_action.choose_font_to_open());
    app.add_action(&open_action);
    app.set_accels_for_action("app.open", &["<Primary>o"]);
    shell.rebuild_recent();
    let shell_for_undo = shell.clone();
    undo.connect_clicked(move |_| shell_for_undo.step_history(true));
    let shell_for_redo = shell.clone();
    redo.connect_clicked(move |_| shell_for_redo.step_history(false));
    for (name, accel, is_undo) in [
        ("undo", "<Primary>z", true),
        ("redo", "<Primary><Shift>z", false),
    ] {
        let action = gtk::gio::SimpleAction::new(name, None);
        let shell_for_action = shell.clone();
        let app_for_action = app.clone();
        action.connect_activate(move |_, _| {
            if !undo_typing(&app_for_action, is_undo) {
                shell_for_action.step_history(is_undo);
            }
        });
        app.add_action(&action);
        app.set_accels_for_action(&format!("app.{name}"), &[accel]);
    }

    let quit_action = gtk::gio::SimpleAction::new("quit", None);
    let shell_for_action = shell.clone();
    quit_action.connect_activate(move |_, _| shell_for_action.quit());
    app.add_action(&quit_action);
    app.set_accels_for_action("app.quit", &["<Primary>q"]);
    let new_action = gtk::gio::SimpleAction::new("new", None);
    let shell_for_action = shell.clone();
    new_action.connect_activate(move |_, _| crate::new_font::show(shell_for_action.clone()));
    app.add_action(&new_action);
    app.set_accels_for_action("app.new", &["<Primary>n"]);

    // The size that the person last left the window at, from the app's own
    // settings, so that a test run's window is never another's (item 172).
    if let Some(saved) = loveletter_font::Settings::load().window_frame
        && let Some((width, height)) = saved.split_once('x')
        && let (Ok(width), Ok(height)) = (width.trim().parse::<i32>(), height.trim().parse::<i32>())
        && width >= 600
        && height >= 320
    {
        window.set_default_size(width, height);
    }
    let window_for_close = window.clone();
    window.connect_close_request(move |_| {
        keep_window_size(&window_for_close);
        gtk::glib::Propagation::Proceed
    });

    if let Some(path) = font {
        shell.open_path(path);
    }
    window.present();
}

/// Keep the main window's size in `settings.json`, where the next start
/// finds it.
/// `LOVELETTER_UI_TREE=1`: write to the error output which window is
/// active, which window a key arrived at, and when the editor took the
/// keyboard. A blackbox run sets the switch, so that a key which went to
/// the wrong window can be found in the log. The time is the clock's, in
/// milliseconds, so that the lines sort with the driver's lines.
pub fn say_keyboard(what: impl FnOnce() -> String) {
    static WANTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *WANTED.get_or_init(|| std::env::var_os("LOVELETTER_UI_TREE").is_some()) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        eprintln!("keyboard: {now} app: {}", what());
    }
}

/// A tick that comes this much later than its half second is reported.
const LATE_TICK: std::time::Duration = std::time::Duration::from_secs(2);

/// Write to the error output that the main loop ran no tick for `gap`, when
/// the gap is long. The main loop also answers the accessibility bus, so a
/// screen reader or a test driver waited that long too.
fn say_late_tick(gap: std::time::Duration) {
    if gap > LATE_TICK {
        eprintln!(
            "loveletter: the main loop ran no tick for {:.1} s",
            gap.as_secs_f64()
        );
    }
}

/// Write to the error output that one tick itself took `took`, when that
/// was long: then the tick's own work held the main thread.
fn say_long_tick(took: std::time::Duration) {
    if took > LATE_TICK {
        eprintln!(
            "loveletter: one tick of the main loop took {:.1} s",
            took.as_secs_f64()
        );
    }
}

/// Say in the log each time `window` becomes the active window or stops
/// being it (see [`say_keyboard`]).
pub fn say_when_active(window: &impl IsA<gtk::Window>) {
    window.connect_is_active_notify(|window| {
        say_keyboard(|| {
            format!(
                "the window {:?} is {}",
                window.title().unwrap_or_default(),
                if window.is_active() {
                    "active"
                } else {
                    "not active"
                }
            )
        });
    });
}

fn keep_window_size(window: &impl IsA<gtk::Widget>) {
    let (width, height) = (window.width(), window.height());
    if width >= 600 && height >= 320 {
        let _ = loveletter_font::Settings::update(|s| {
            s.window_frame = Some(format!("{width}x{height}"));
        });
    }
}

/// A row of the primary menu, named by its shared identifier.
/// Every entry of the menu closes it when pressed, whatever it goes on to
/// do. GTK closes a popover by itself only for a pointer click. An entry
/// activated through the keyboard or assistive technology left it open, so
/// the next press of the menu button closed it instead of opening it.
fn close_on_press(menu: &gtk::Box, popover: &gtk::Popover) {
    let mut child = menu.first_child();
    while let Some(widget) = child {
        if let Some(button) = widget.downcast_ref::<gtk::Button>() {
            let popover = popover.clone();
            button.connect_clicked(move |_| popover.popdown());
        }
        child = widget.next_sibling();
    }
}

/// A menu entry whose caption is data, not a translated caption: a recent
/// font's name.
fn plain_menu_button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).has_frame(false).build();
    identify(&button, id);
    button
}

/// The language of the app's text: the one chosen in Preferences, else the
/// first of the system's languages that loveletter is translated into, else
/// English.
fn language_in_effect() -> loveletter_font::Language {
    let preferred: Vec<String> = gtk::glib::language_names()
        .iter()
        .map(|l| l.to_string())
        .collect();
    loveletter_font::Settings::load()
        .language_in_effect(loveletter_font::Language::first_spoken(&preferred))
        .0
}

/// The last-change line after Undo or Redo: the other styles that a
/// family-wide change was stepped in too, and those left as they are (see
/// [`loveletter_format::step_in_family`]). Empty for a change of one style.
fn stepped_line(undo: bool, carry: &[loveletter_format::StyleCarry]) -> String {
    let stepped: Vec<String> = carry
        .iter()
        .filter(|c| c.carried)
        .map(|c| c.style.clone())
        .collect();
    let kept: Vec<String> = carry
        .iter()
        .filter(|c| !c.carried && c.error.is_some())
        .map(|c| c.style.clone())
        .collect();
    ids::stepped_in_styles_line(undo, &stepped, &kept)
}

/// The line after Lay Out Stale Han Characters, from what `glyph compose
/// --stale` counted.
fn composed_stale_line(again: &loveletter_font::han_compose::ComposedAgain) -> String {
    let left: Vec<(String, &str)> = again
        .left
        .iter()
        .map(|l| {
            (
                l.ch.map_or_else(|| l.glyph.clone(), String::from),
                l.reason.as_str(),
            )
        })
        .collect();
    let left: Vec<(&str, &str)> = left.iter().map(|(c, r)| (c.as_str(), *r)).collect();
    ids::composed_stale_line(again.chosen, again.composed, again.version_updated, &left)
}

fn menu_button(title: fn() -> &'static str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().has_frame(false).build();
    crate::captions::caption(&button, crate::captions::Place::ButtonLabel, title);
    identify(&button, id);
    button
}

/// A finished export: the last-change line, the file's name, and its size
/// against the budget.
#[derive(Debug)]
pub struct Exported {
    pub line: String,
    pub name: String,
    /// A web font's bytes and the bytes of the TrueType that it was made
    /// from; `None` for a TrueType export.
    pub web: Option<(u64, u64)>,
    pub size: loveletter_compile::size_budget::SizeReport,
    /// Older copies of it installed on the system, as `font build` names
    /// them under `installed_older`.
    pub installed: Vec<loveletter_compile::installed_copies::InstalledCopy>,
}

/// What one grid cell shows without the parsed scene: its label, its
/// badge, and everything that the drawn shape depends on, all cheap to read.
/// Two cells with equal specs draw the same thing. So a refresh keeps a
/// cell's widget, and the scene that its draw closure holds, while the spec
/// is unchanged. It rebuilds only the cells whose spec changed.
#[derive(Debug, Clone, PartialEq)]
struct GridCellSpec {
    name: String,
    /// The glyph's first code point, as a character (empty for a glyph with
    /// none). The grid's right-click menu copies it.
    character: String,
    text: String,
    placeholder: bool,
    sha: String,
    badge: Option<(String, String, String)>,
    advance: f64,
    ascender: f64,
    descender: f64,
    em: f64,
}

impl GridCellSpec {
    /// The full cell, with its outline parsed into a scene, for the
    /// cells a refresh actually builds or rebuilds.
    fn content(&self, font: &loveletter_font::Font) -> CellContent {
        let scene = font
            .glyphs
            .get(&self.name)
            .and_then(|g| glyph_scene(font, g, &SceneOptions::SHAPE).ok())
            .unwrap_or_default();
        CellContent {
            name: self.name.clone(),
            text: self.text.clone(),
            placeholder: self.placeholder,
            scene,
            outline_sha: self.sha.clone(),
            badge: self.badge.clone(),
        }
    }
}

/// The font that a file chosen in the file chooser stands for: the UFO for
/// a file inside a `.ufo` folder, and the file itself otherwise.
fn font_of(chosen: &Path) -> PathBuf {
    match chosen.parent() {
        Some(folder)
            if folder
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ufo")) =>
        {
            folder.to_path_buf()
        }
        _ => chosen.to_path_buf(),
    }
}

impl Shell {
    fn popdown_menu(&self) {
        // The popover closes itself once its button has been activated; nothing to do.
    }

    /// Open the font at `path`, remember it, and show it. When the font
    /// cannot be opened, the reason goes to the status line in plain words.
    pub fn open_path(self: &Rc<Self>, path: &Path) {
        self.popover.popdown();
        match FamilySession::open(path, None, ACTOR) {
            Ok(session) => {
                self.set_session(session);
                self.remember(path);
            }
            Err(e) => {
                self.set_status(&plain_error(tr!("Could not open the font"), &e));
                // A status line is easy to miss in a window that looks empty.
                // So the reason and the next step go in an alert, and the app
                // stays open for Open Recent or another font.
                let mut detail = loveletter_ui_text::message(&e.message);
                if let Some(hint) = &e.hint {
                    detail = format!("{detail}\n\n{}", loveletter_ui_text::message(hint));
                }
                crate::alert::show(
                    &self.window,
                    &crate::alert::Alert {
                        id: ids::OPEN_FAILED_ALERT,
                        title: tr!("Could not open the font"),
                        detail: &detail,
                        answers: &[crate::alert::Answer {
                            id: "ok",
                            caption: tr!("OK"),
                            name: ids::OPEN_FAILED_OK,
                        }],
                        default: "ok",
                        close: "ok",
                        destructive: None,
                    },
                    |_| {},
                );
            }
        }
    }

    /// Open…: the platform's file chooser, for a designspace or a UFO. The
    /// chooser opens files, and a UFO is a folder, so the person chooses one
    /// of the UFO's files and the app opens the UFO that holds it.
    pub fn choose_font_to_open(self: &Rc<Self>) {
        self.popover.popdown();
        let dialog = gtk::FileDialog::builder().title(tr!("Open Font")).build();
        // The chooser starts in the folder that holds the open font, as the
        // GNOME apps start beside the open document. With no font open, the
        // chooser starts where GTK puts it: in the folder that the person
        // used last.
        let beside = self.session.borrow().as_ref().and_then(|s| s.folder());
        if let Some(folder) = beside {
            dialog.set_initial_folder(Some(&gtk::gio::File::for_path(folder)));
        }
        let shell = self.clone();
        dialog.open(
            Some(&self.window),
            gtk::gio::Cancellable::NONE,
            move |result| {
                if let Ok(file) = result
                    && let Some(path) = file.path()
                {
                    shell.open_path(&font_of(&path));
                }
            },
        );
    }

    /// Where an export goes unless the user chooses otherwise; `None` without
    /// a font.
    pub fn proposed_export_path(&self) -> Option<PathBuf> {
        let guard = self.session.borrow();
        let session = guard.as_ref()?;
        let font = session.font();
        Some(crate::export::proposed_path(
            session.store().root(),
            &font.info.family,
            &font.info.style_name,
        ))
    }

    /// Where a web specimen goes unless the user chooses otherwise; `None`
    /// without a font.
    pub fn proposed_web_specimen_folder(&self) -> Option<PathBuf> {
        let guard = self.session.borrow();
        let session = guard.as_ref()?;
        let font = session.font();
        Some(crate::web_specimen::proposed_folder(
            session.store().root(),
            &font.info.family,
            &font.info.style_name,
        ))
    }

    /// Start writing a web specimen on a background thread. This does exactly
    /// what `loveletter font specimen --web <folder> [--style <name>]` does:
    /// every style of the family, or the one that `style` names.
    pub fn web_specimen_in_background(
        &self,
        out: &Path,
        style: Option<&str>,
    ) -> loveletter_font::Result<
        std::sync::mpsc::Receiver<
            loveletter_font::Result<loveletter_compile::web_specimen::Specimen>,
        >,
    > {
        // Never write a font that is older than the one on disk.
        self.tick();
        let guard = self.session.borrow();
        let session = guard.as_ref().ok_or_else(|| {
            loveletter_font::Error::new(loveletter_font::ErrorCode::Usage, "no font is open")
        })?;
        let store = session.store().clone();
        let font = session.font().clone();
        let out = out.to_path_buf();
        let style = style.map(str::to_owned);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(loveletter_compile::web_specimen::write_specimen(
                &store,
                &font,
                style.as_deref(),
                &out,
            ));
        });
        Ok(rx)
    }

    /// Start an export on a background thread. This does exactly what
    /// `loveletter font build --out <path>` does. The receiver gets the line
    /// to show, or the error.
    pub fn export_in_background(
        &self,
        out: &Path,
        variable: bool,
        budget: u64,
    ) -> loveletter_font::Result<std::sync::mpsc::Receiver<loveletter_font::Result<Exported>>> {
        // Never build a font that is older than the one on disk.
        self.tick();
        let guard = self.session.borrow();
        let session = guard.as_ref().ok_or_else(|| {
            loveletter_font::Error::new(loveletter_font::ErrorCode::Usage, "no font is open")
        })?;
        let root = session.store().root().to_path_buf();
        let source = session.store().build_path().to_path_buf();
        let font = session.font().clone();
        let out = out.to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let exported =
                loveletter_compile::export::export(&font, &root, &source, &out, variable, budget);
            let _ = tx.send(exported.map(|exported| {
                let built = &exported.built;
                let name = built
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let line = if built.axes > 0 {
                    ids::export_variable_line(built.glyph_count, built.axes, &name)
                } else {
                    ids::export_line(built.glyph_count, &name)
                };
                Exported {
                    line,
                    web: exported.web.map(|_| (built.bytes, exported.truetype_bytes)),
                    name,
                    size: exported.size,
                    installed: exported.installed,
                }
            }));
        });
        Ok(rx)
    }

    /// Apply the suggested style, as `font suggest --apply` does.
    pub fn apply_suggestion(&self) {
        self.popover.popdown();
        let ops = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            loveletter_font::suggest(session.font()).ops(session.font())
        };
        let op = Op::Batch {
            label: Some("apply suggested style".into()),
            ops,
        };
        self.edit(
            move |session| session.execute(op),
            |this, outcome| match outcome {
                Ok(_) => {
                    this.last_change
                        .set_label(tr!("Applied the suggested style"));
                    this.refresh();
                }
                Err(e) => this.set_status(&plain_error(tr!("Could not apply the style"), &e)),
            },
        );
    }

    /// Open the grid's right-click menu over the cell at `(x, y)` (grid
    /// coordinates), offering that glyph's character and name.
    fn show_cell_menu(&self, x: f64, y: f64) {
        // The cell under the point: the grid's child that holds the widget
        // picked there, and the glyph whose name its label carries.
        let mut picked = self.grid.pick(x, y, gtk::PickFlags::DEFAULT);
        let grid = self.grid.clone().upcast::<gtk::Widget>();
        while let Some(widget) = picked.clone() {
            if widget.parent().as_ref() == Some(&grid) {
                break;
            }
            picked = widget.parent();
        }
        let Some(label) = picked
            .and_then(|child| child.first_child())
            .and_then(|cell| crate::grid::cell_label(&cell))
        else {
            return;
        };
        let id = label.widget_name();
        let Some((character, name)) = self
            .grid_cells
            .borrow()
            .iter()
            .find(|spec| ids::glyph_cell(&spec.name) == id.as_str())
            .map(|spec| (spec.character.clone(), spec.name.clone()))
        else {
            return;
        };
        self.cell_menu.show(x, y, character, name);
    }

    /// Put the agent briefing (`prompt`) on the clipboard.
    pub fn copy_briefing(&self) {
        self.popover.popdown();
        let text = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            let mut text = loveletter_font::briefing(session.font());
            if let Some(score) = self.last_score.borrow().as_ref() {
                text.push_str(&loveletter_font::score::prompt_section(score));
            }
            text
        };
        self.window.clipboard().set_text(&text);
        self.last_change.set_label(ids::briefing_copied());
    }

    /// Font > Auto Kern from Words: what `kern auto --words` does, as one
    /// undo step. The frequent pairs of the font's scripts set the
    /// sidebearings, and then only the pairs that words hold are kerned. The
    /// work is computed off the main thread, in the dialog that Auto Kern
    /// shows (see [`Self::auto_kern`]).
    pub fn auto_kern_words(self: &Rc<Self>) {
        self.start_kerning(true);
    }

    /// Font > Auto Kern: what `kern auto` does, as one undo step (see
    /// [`Self::start_kerning`]).
    pub fn auto_kern(self: &Rc<Self>) {
        self.start_kerning(false);
    }

    /// Auto Kern, or Auto Kern from Words (`words`). The pairs are computed
    /// and written off the main thread, in a session of its own, while a
    /// dialog shows the work and offers Cancel. On a font of hundreds of
    /// ideographs that takes seconds, and the window keeps responding
    /// meanwhile. The window follows the write as it follows any other. Only
    /// one kerning runs at a time: a press while one is at work changes
    /// nothing.
    fn start_kerning(self: &Rc<Self>, words: bool) {
        self.popover.popdown();
        if !self.kerning_idle() {
            return;
        }
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        *self.auto_kern_task.borrow_mut() = Some(WriteTask::start(
            place.path().to_path_buf(),
            move |commit, _| place.kern(words, commit),
        ));
        let shell = Rc::downgrade(self);
        let title = if words {
            tr!("Auto Kern from Words")
        } else {
            tr!("Auto Kern")
        };
        let dialog = crate::auto_kern::AutoKernDialog::show(&self.window, title, move || {
            if let Some(shell) = shell.upgrade() {
                shell.cancel_auto_kern();
            }
        });
        *self.auto_kern_dialog.borrow_mut() = Some(dialog);
    }

    /// The tick: show what Auto Kern is doing. Once its write is taken in,
    /// report how many pairs it kerned, kept and left out, as `kern auto` (or
    /// `kern auto --words`) does.
    fn poll_auto_kern(&self) {
        if let Some(job) = self.auto_kern_task.borrow().as_ref()
            && let Some(dialog) = self.auto_kern_dialog.borrow().as_ref()
        {
            dialog.show_progress(job.task.committed());
        }
        let Some(end) = self.poll_write(&self.auto_kern_task) else {
            return;
        };
        self.close_auto_kern_dialog();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.session.borrow_mut().as_mut() {
                    session.record_carry(worked.carry, worked.only);
                }
                let line = match worked.extra {
                    loveletter_format::Kerned::Shapes(auto) => {
                        ids::kern_line(auto.pairs, auto.kept.len(), auto.full_width.glyphs)
                    }
                    loveletter_format::Kerned::Words(fit) => ids::kern_words_line(
                        fit.kerning.pairs,
                        fit.sidebearings.len(),
                        fit.dropped,
                        fit.kerning.full_width.glyphs,
                    ),
                };
                self.set_last_change(&line);
                self.add_to_last_change(&self.other_styles_not_kerned());
                self.show_pending_carry();
            }
            WriteEnd::Unchanged(kerned) => {
                let left_out = match kerned {
                    loveletter_format::Kerned::Shapes(auto) => auto.full_width.glyphs,
                    loveletter_format::Kerned::Words(fit) => fit.kerning.full_width.glyphs,
                };
                let part = self.other_styles_not_kerned();
                let line = ids::nothing_to_kern_line(left_out);
                self.set_status(&if part.is_empty() {
                    line
                } else {
                    format!("{line}; {part}")
                });
            }
            WriteEnd::Failed(e) => self.set_status(&plain_error(tr!("Could not kern"), &e)),
            WriteEnd::Elsewhere(font) => {
                self.set_status(&ids::written_elsewhere_line(&font_label(&font)))
            }
            WriteEnd::Stopped => self.set_status(&ids::auto_kern_cancelled_line()),
        }
        self.after_write();
    }

    /// Cancel in the Auto Kern dialog (or Escape, or its close button): the
    /// work stops and the font stays as it was. Once the font is being
    /// written it is too late, and Cancel is grey; the dialog closes when
    /// the write is done.
    fn cancel_auto_kern(&self) {
        let called_off = if self.auto_kern_vertical_task.borrow().is_some() {
            self.auto_kern_vertical_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.cancel())
        } else {
            self.auto_kern_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.cancel())
        };
        if !called_off {
            return;
        }
        self.auto_kern_task.borrow_mut().take();
        self.auto_kern_vertical_task.borrow_mut().take();
        self.refresh();
        self.close_auto_kern_dialog();
        self.set_status(&ids::auto_kern_cancelled_line());
    }

    fn close_auto_kern_dialog(&self) {
        if let Some(dialog) = self.auto_kern_dialog.borrow_mut().take() {
            dialog.close();
        }
    }

    /// Whether no kerning is under way. Only one runs at a time, in the one
    /// dialog.
    fn kerning_idle(&self) -> bool {
        self.auto_kern_task.borrow().is_none() && self.auto_kern_vertical_task.borrow().is_none()
    }

    /// Auto Kern Vertical is offered while the font is set vertically and
    /// no kerning is under way. Otherwise it is grey, and its tooltip explains
    /// why.
    fn offer_auto_kern_vertical(&self, vertical: bool) {
        self.auto_kern_vertical
            .set_sensitive(vertical && self.kerning_idle());
        let tip = if vertical {
            ids::auto_kern_vertical_help()
        } else {
            ids::auto_kern_vertical_reason()
        };
        self.auto_kern_vertical.set_tooltip_text(Some(&tip));
    }

    /// Font › Vertical Text set to `on`: what `font vertical on` (or `off`)
    /// does, as one undo step. Setting the box to the state that the font is
    /// already in (a refresh showing it) changes nothing.
    pub fn set_vertical_text(&self, on: bool) {
        if self.with_font(|f| f.vertical) != Some(!on) {
            return;
        }
        self.popover.popdown();
        let op = self.with_font(|font| {
            if on {
                loveletter_font::vertical::vertical_on_op(font).map(|(op, _)| op)
            } else {
                Ok(loveletter_font::vertical::vertical_off_op(font).0)
            }
        });
        let failed = |this: &Shell, e: &Error| {
            this.refresh();
            this.set_status(&plain_error(tr!("Could not set the font vertically"), e));
        };
        let op = match op {
            Some(Ok(Some(op))) => op,
            Some(Ok(None)) | None => {
                self.refresh();
                return;
            }
            Some(Err(e)) => {
                failed(self, &e);
                return;
            }
        };
        self.edit(
            move |session| session.execute(op).map(|_| ()),
            move |this, outcome| match outcome {
                Ok(()) => {
                    this.refresh();
                    let (vertical, forms) = this
                        .with_font(|font| {
                            let forms = font
                                .glyphs
                                .values()
                                .filter(|g| {
                                    g.alternate.as_ref().is_some_and(|a| {
                                        a.feature == loveletter_font::AlternateFeature::Vert
                                    })
                                })
                                .count();
                            (font.vertical, forms)
                        })
                        .unwrap_or((false, 0));
                    this.set_last_change(&ids::vertical_text_line(vertical, forms));
                }
                Err(e) => failed(this, &e),
            },
        );
    }

    /// Font › Proportional Advances set to `on`: what `font proportional on`
    /// (or `off`) does, as one undo step. Setting the box to the state that
    /// the font is already in changes nothing.
    pub fn set_proportional(&self, on: bool) {
        if self.with_font(|f| f.proportional.is_empty()) != Some(on) {
            return;
        }
        self.popover.popdown();
        let op = self.with_font(|font| {
            if on {
                loveletter_font::proportional::proportional_on_op(font).map(|(op, _)| op)
            } else {
                Ok(loveletter_font::proportional::proportional_off_op(font).0)
            }
        });
        let failed = |this: &Shell, e: &Error| {
            this.refresh();
            this.set_status(&plain_error(
                tr!("Could not change the proportional advances"),
                e,
            ));
        };
        let op = match op {
            Some(Ok(Some(op))) => op,
            Some(Ok(None)) | None => {
                self.refresh();
                self.set_status(&ids::no_proportional_line());
                return;
            }
            Some(Err(e)) => {
                failed(self, &e);
                return;
            }
        };
        self.edit(
            move |session| session.execute(op).map(|_| ()),
            move |this, outcome| match outcome {
                Ok(()) => {
                    this.refresh();
                    let glyphs = this.with_font(|f| f.proportional.len()).unwrap_or(0);
                    this.set_last_change(&ids::proportional_line(glyphs > 0, glyphs));
                }
                Err(e) => failed(this, &e),
            },
        );
    }

    /// Font › One Pen for Ideographs set to `on`: what `font weight-policy
    /// one-pen` (or `even-colour`) does, as one undo step. Choosing one pen
    /// also removes the pen scales that this style stored, and the status
    /// line says how many, and how many pens that a person set it kept.
    /// While the box is mixed (the style still keeps pen scales), a click
    /// chooses one pen again, which removes them. Otherwise, setting the box
    /// to the state that the font is already in changes nothing: the window
    /// sets it so whenever the font changes.
    pub fn set_one_pen(&self, on: bool) {
        use loveletter_font::weight_policy::{WeightPolicy, choose};
        let again = self.one_pen.is_inconsistent();
        let policy = if on || again {
            WeightPolicy::OnePen
        } else {
            WeightPolicy::EvenColour
        };
        if again {
            // The click unticked the box; it stays ticked under one pen.
            // Ticking it again changes nothing, since the font chose one
            // pen already.
            self.one_pen.set_inconsistent(false);
            self.one_pen.set_active(true);
        }
        let Some(Some(choice)) = self.with_font(|font| {
            (again || font.weight_policy != policy).then(|| choose(font, policy))
        }) else {
            return;
        };
        let (cleared, kept) = (choice.cleared.len(), choice.kept.len());
        let Some(op) = choice.op else {
            return;
        };
        let on = on || again;
        self.popover.popdown();
        let work = move |session: &mut FamilySession| session.execute(op).map(|_| ());
        let then = move |this: &Shell, outcome: loveletter_font::Result<()>| match outcome {
            Ok(()) => {
                this.refresh();
                this.set_last_change(&ids::one_pen_line(on, cleared, kept));
            }
            Err(e) => {
                this.refresh();
                this.set_status(&plain_error(
                    tr!("Could not choose the pen for the ideographs"),
                    &e,
                ));
            }
        };
        // Removing the stored scales draws each of those ideographs again,
        // which takes seconds in a large font: that runs off the main thread.
        // The record of the choice alone does not.
        if cleared > 0 {
            self.set_status(&ids::one_pen_working_line(cleared));
            self.edit_off_main_thread(work, then);
        } else {
            self.edit(work, then);
        }
    }

    /// Even the Colour is offered unless the font draws every ideograph
    /// with one pen; then its tooltip says why it is grey.
    fn offer_even_colour(&self, one_pen: bool) {
        self.even_colour.set_sensitive(!one_pen);
        let tip = one_pen.then(ids::even_colour_reason);
        self.even_colour.set_tooltip_text(tip.as_deref());
    }

    /// Font › Auto Kern Vertical: what `kern auto --vertical` does, as one
    /// undo step. It is computed and written off the main thread, in a session
    /// of its own, while the Auto Kern dialog shows the work and offers Cancel.
    pub fn auto_kern_vertical(self: &Rc<Self>) {
        self.popover.popdown();
        if !self.kerning_idle() {
            return;
        }
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        if self.with_font(|f| f.vertical) != Some(true) {
            self.set_status(&ids::auto_kern_vertical_reason());
            return;
        }
        *self.auto_kern_vertical_task.borrow_mut() = Some(WriteTask::start(
            place.path().to_path_buf(),
            move |commit, _| place.kern_vertical(commit),
        ));
        self.offer_auto_kern_vertical(true);
        let shell = Rc::downgrade(self);
        let dialog = crate::auto_kern::AutoKernDialog::show(
            &self.window,
            tr!("Auto Kern Vertical"),
            move || {
                if let Some(shell) = shell.upgrade() {
                    shell.cancel_auto_kern();
                }
            },
        );
        *self.auto_kern_dialog.borrow_mut() = Some(dialog);
    }

    /// The tick: show what Auto Kern Vertical is doing. Once its write is
    /// taken in, report how many column pairs it kerned and kept.
    fn poll_auto_kern_vertical(&self) {
        if let Some(job) = self.auto_kern_vertical_task.borrow().as_ref()
            && let Some(dialog) = self.auto_kern_dialog.borrow().as_ref()
        {
            dialog.show_progress(job.task.committed());
        }
        let Some(end) = self.poll_write(&self.auto_kern_vertical_task) else {
            return;
        };
        self.close_auto_kern_dialog();
        // The window is refreshed first. A refresh writes the counts on the
        // status line, and the outcome shown below must stay there.
        self.refresh();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.session.borrow_mut().as_mut() {
                    session.record_carry(worked.carry, worked.only);
                }
                self.set_last_change(&ids::vertical_kern_line(
                    worked.extra.kerned,
                    worked.extra.kept,
                ));
                self.show_pending_carry();
            }
            WriteEnd::Unchanged(_) => self.set_status(&ids::nothing_to_kern_vertically_line()),
            WriteEnd::Failed(e) => {
                self.set_status(&plain_error(tr!("Could not kern the column"), &e))
            }
            WriteEnd::Elsewhere(font) => {
                self.set_status(&ids::written_elsewhere_line(&font_label(&font)))
            }
            WriteEnd::Stopped => self.set_status(&ids::auto_kern_cancelled_line()),
        }
        self.after_write();
    }

    /// Font › Even the Letters: what `font even --letters` does, as one undo
    /// step. Each letter takes the pen scale that brings its stroke weight to
    /// its set's median. The letters are measured and drawn again off the
    /// main thread, in a session of its own, and the status line says so
    /// meanwhile.
    pub fn even_letters(&self) {
        if self.session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let work = |session: &mut FamilySession| {
            let mut evening = loveletter_font::letter_colour::even_letters(session.font(), &[])?;
            let counts = (evening.evened.len(), evening.sets.len());
            match evening.op.take() {
                Some(op) => session.execute(op).map(|_| Some(counts)),
                None => Ok(None),
            }
        };
        let then = |this: &Shell, outcome: loveletter_font::Result<Option<(usize, usize)>>| {
            this.refresh();
            match outcome {
                Ok(Some((letters, sets))) => {
                    this.set_last_change(&ids::evened_letters_line(letters, sets));
                }
                Ok(None) => this.set_status(&ids::letters_even_line()),
                Err(e) => this.set_status(&plain_error(tr!("Could not even the letters"), &e)),
            }
        };
        self.set_status(&ids::even_letters_working_line());
        self.edit_off_main_thread(work, then);
    }

    /// Font › Even the Colour: what `font even` does, as one undo step. Each
    /// glyph's share of the pen (the fraction of the pen width that it is
    /// drawn at) is measured, set and written off the main thread, in a
    /// session of its own. A dialog shows how far the work got. Cancel leaves
    /// the font as it was, until the font is being written. The window
    /// follows the write as it follows any other. On a set of hundreds of
    /// ideographs, drawing them again takes seconds, and the window keeps
    /// responding meanwhile.
    pub fn even_colour(self: &Rc<Self>) {
        if self.even_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        *self.even_task.borrow_mut() = Some(WriteTask::start(
            place.path().to_path_buf(),
            move |commit, told| place.even_colour(commit, told),
        ));
        let shell = Rc::downgrade(self);
        let dialog = crate::even_colour::EvenColourDialog::show(&self.window, move || {
            if let Some(shell) = shell.upgrade() {
                shell.cancel_even();
            }
        });
        *self.even_dialog.borrow_mut() = Some(dialog);
    }

    /// The tick: show how far Even the Colour got. Once its write is taken
    /// in, report how many shares were set and the spread before and after,
    /// as `font even` does.
    fn poll_even(&self) {
        if let Some(job) = self.even_task.borrow().as_ref()
            && let Some(dialog) = self.even_dialog.borrow().as_ref()
        {
            let (done, total) = job.progress();
            dialog.show_progress(done, total, job.task.committed());
        }
        let Some(end) = self.poll_write(&self.even_task) else {
            return;
        };
        self.close_even_dialog();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.session.borrow_mut().as_mut() {
                    session.record_carry(worked.carry, worked.only);
                }
                let change = worked.extra;
                self.set_last_change(&ids::evened_line(
                    change.evened.len(),
                    change.held.len(),
                    change.spread_before,
                    change.spread_after,
                ));
                self.show_pending_carry();
            }
            WriteEnd::Unchanged(_) => self.set_status(tr!(
                "Nothing to even: every ideograph is at the set's colour"
            )),
            WriteEnd::Failed(e) => {
                self.set_status(&plain_error(tr!("Could not even the colour"), &e));
            }
            WriteEnd::Elsewhere(font) => {
                self.set_status(&ids::written_elsewhere_line(&font_label(&font)))
            }
            WriteEnd::Stopped => self.set_status(&ids::even_colour_cancelled_line()),
        }
        self.after_write();
    }

    /// Cancel in the Even the Colour dialog (or Escape, or its close
    /// button): the work stops and the font stays as it was. Once the font
    /// is being written it is too late, and Cancel is grey; the dialog
    /// closes when the write is done.
    fn cancel_even(&self) {
        let called_off = self
            .even_task
            .borrow()
            .as_ref()
            .is_some_and(|j| j.task.cancel());
        if !called_off {
            return;
        }
        self.even_task.borrow_mut().take();
        self.close_even_dialog();
        self.set_status(&ids::even_colour_cancelled_line());
    }

    fn close_even_dialog(&self) {
        if let Some(dialog) = self.even_dialog.borrow_mut().take() {
            dialog.close();
        }
    }

    /// Font › Balance the Set: what `font balance` does, as one undo step.
    /// The characters are measured, moved and written off the main thread,
    /// in a session of its own. A dialog shows how far the work got. Cancel
    /// leaves the font as it was, until the font is being written.
    pub fn balance_set(self: &Rc<Self>) {
        if self.balance_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        *self.balance_task.borrow_mut() = Some(WriteTask::start(
            place.path().to_path_buf(),
            move |commit, told| place.balance(commit, told),
        ));
        let shell = Rc::downgrade(self);
        let dialog = crate::even_colour::EvenColourDialog::balance(&self.window, move || {
            if let Some(shell) = shell.upgrade() {
                shell.cancel_balance();
            }
        });
        *self.balance_dialog.borrow_mut() = Some(dialog);
    }

    /// The tick: show how far Balance the Set got. Once its write is taken
    /// in, report how many characters it set, and how many stood off their
    /// place before and after, as `font balance` does.
    fn poll_balance(&self) {
        if let Some(job) = self.balance_task.borrow().as_ref()
            && let Some(dialog) = self.balance_dialog.borrow().as_ref()
        {
            let (done, total) = job.progress();
            dialog.show_progress(done, total, job.task.committed());
        }
        let Some(end) = self.poll_write(&self.balance_task) else {
            return;
        };
        self.close_balance_dialog();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.session.borrow_mut().as_mut() {
                    session.record_carry(worked.carry, worked.only);
                }
                let change = worked.extra;
                self.set_last_change(&ids::balanced_line(
                    change.balanced.len(),
                    change.off_centre_before,
                    change.off_centre_after,
                    change.held.len(),
                ));
                self.show_pending_carry();
            }
            WriteEnd::Unchanged(_) => {
                self.set_status(tr!("Nothing to balance: every ideograph sits in its place"))
            }
            WriteEnd::Failed(e) => {
                self.set_status(&plain_error(tr!("Could not balance the set"), &e));
            }
            WriteEnd::Elsewhere(font) => {
                self.set_status(&ids::written_elsewhere_line(&font_label(&font)))
            }
            WriteEnd::Stopped => self.set_status(&ids::balance_cancelled_line()),
        }
        self.after_write();
    }

    /// Cancel in the Balance the Set dialog (or Escape, or its close
    /// button): the work stops and the font stays as it was. Once the font
    /// is being written it is too late, and Cancel is grey.
    fn cancel_balance(&self) {
        let called_off = self
            .balance_task
            .borrow()
            .as_ref()
            .is_some_and(|j| j.task.cancel());
        if !called_off {
            return;
        }
        self.balance_task.borrow_mut().take();
        self.close_balance_dialog();
        self.set_status(&ids::balance_cancelled_line());
    }

    fn close_balance_dialog(&self) {
        if let Some(dialog) = self.balance_dialog.borrow_mut().take() {
            dialog.close();
        }
    }

    /// Font › Lay Out Stale Han Characters: what `glyph compose --stale`
    /// does, as one undo step. The characters are laid out and written off
    /// the main thread, in a session of its own. A dialog shows how many are
    /// done. Cancel leaves the font as it was, until the font is being
    /// written.
    pub fn compose_stale(self: &Rc<Self>) {
        if self.compose_stale_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        *self.compose_stale_task.borrow_mut() = Some(WriteTask::start(
            place.path().to_path_buf(),
            move |commit, told| place.compose_stale(commit, told),
        ));
        let shell = Rc::downgrade(self);
        let dialog = crate::even_colour::EvenColourDialog::compose_stale(&self.window, move || {
            if let Some(shell) = shell.upgrade() {
                shell.cancel_compose_stale();
            }
        });
        *self.compose_stale_dialog.borrow_mut() = Some(dialog);
    }

    /// The tick: show how many stale characters are laid out. Once the
    /// write is taken in, report what was laid out, as `glyph compose
    /// --stale` counts it.
    fn poll_compose_stale(&self) {
        if let Some(job) = self.compose_stale_task.borrow().as_ref()
            && let Some(dialog) = self.compose_stale_dialog.borrow().as_ref()
        {
            let (done, total) = job.progress();
            dialog.show_progress(done, total, job.task.committed());
        }
        let Some(end) = self.poll_write(&self.compose_stale_task) else {
            return;
        };
        self.close_compose_stale_dialog();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.session.borrow_mut().as_mut() {
                    session.record_carry(worked.carry, worked.only);
                }
                self.set_last_change(&composed_stale_line(&worked.extra));
                self.show_pending_carry();
            }
            WriteEnd::Unchanged(again) => self.set_status(&composed_stale_line(&again)),
            WriteEnd::Failed(e) => {
                self.set_status(&plain_error(
                    tr!("Could not lay out the stale Han characters"),
                    &e,
                ));
            }
            WriteEnd::Elsewhere(font) => {
                self.set_status(&ids::written_elsewhere_line(&font_label(&font)))
            }
            WriteEnd::Stopped => self.set_status(&ids::compose_stale_cancelled_line()),
        }
        self.after_write();
    }

    /// Cancel in the Lay Out Stale Han Characters dialog (or Escape, or its
    /// close button): the work stops and the font stays as it was. Once the
    /// font is being written it is too late, and Cancel is grey.
    fn cancel_compose_stale(&self) {
        let called_off = self
            .compose_stale_task
            .borrow()
            .as_ref()
            .is_some_and(|j| j.task.cancel());
        if !called_off {
            return;
        }
        self.compose_stale_task.borrow_mut().take();
        self.close_compose_stale_dialog();
        self.set_status(&ids::compose_stale_cancelled_line());
    }

    fn close_compose_stale_dialog(&self) {
        if let Some(dialog) = self.compose_stale_dialog.borrow_mut().take() {
            dialog.close();
        }
    }

    /// Whether the Compose Han dialog is open. Only one is open at a time.
    pub fn compose_han_open(&self) -> bool {
        self.compose_han_dialog.borrow().is_some()
    }

    /// Keep the Compose Han dialog while it is open.
    pub fn keep_compose_han(&self, dialog: Rc<crate::compose_han::ComposeHanDialog>) {
        *self.compose_han_dialog.borrow_mut() = Some(dialog);
    }

    /// Close the Compose Han dialog.
    pub fn drop_compose_han(&self) {
        if let Some(dialog) = self.compose_han_dialog.borrow_mut().take() {
            dialog.close();
        }
    }

    /// Compose in the Compose Han dialog: what `font compose --han <n>` or
    /// `font compose --han --missing` does, as one undo step. A session of its
    /// own computes and writes it off the main thread. `false` when it could
    /// not start (no font, or a composition already under way).
    pub fn start_compose_han(&self, request: loveletter_font::han_missing::HanRequest) -> bool {
        if self.compose_han_task.borrow().is_some() {
            return false;
        }
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            self.set_status(tr!("Open or create a font first."));
            return false;
        };
        *self.compose_han_task.borrow_mut() = Some(WriteTask::start(
            place.path().to_path_buf(),
            move |commit, _| {
                place.open()?.execute_worked_out_or_nothing(
                    |font| loveletter_font::han_missing::compose_requested(font, &request),
                    commit,
                )
            },
        ));
        true
    }

    /// The tick: show what Compose Han is doing. Once its write is taken in,
    /// report what was composed and what is left to draw, as `font compose`
    /// counts it.
    fn poll_compose_han(&self) {
        if let Some(job) = self.compose_han_task.borrow().as_ref()
            && let Some(dialog) = self.compose_han_dialog.borrow().as_ref()
        {
            dialog.show_progress(job.task.committed());
        }
        let Some(end) = self.poll_write(&self.compose_han_task) else {
            return;
        };
        self.drop_compose_han();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.session.borrow_mut().as_mut() {
                    session.record_carry(worked.carry, worked.only);
                }
                self.set_last_change(&ids::composed_han_line(&worked.extra));
                self.show_pending_carry();
            }
            WriteEnd::Unchanged(_) => self.set_status(&ids::compose_han_nothing_line()),
            WriteEnd::Failed(e) => {
                self.set_status(&plain_error(tr!("Could not compose the characters"), &e));
            }
            WriteEnd::Elsewhere(font) => {
                self.set_status(&ids::written_elsewhere_line(&font_label(&font)))
            }
            WriteEnd::Stopped => self.set_status(&ids::compose_han_cancelled_line()),
        }
        self.after_write();
    }

    /// Cancel (or Escape) in the Compose Han dialog while it works: the
    /// work stops and the font stays as it was. Once the font is being
    /// written it is too late, and Cancel is grey; the dialog closes when
    /// the write is done.
    pub fn cancel_compose_han(&self) {
        let called_off = self
            .compose_han_task
            .borrow()
            .as_ref()
            .is_some_and(|j| j.task.cancel());
        if !called_off {
            return;
        }
        self.compose_han_task.borrow_mut().take();
        self.drop_compose_han();
        self.set_status(&ids::compose_han_cancelled_line());
    }

    /// The tick's check on long work that ends in a write. `None` while the
    /// work runs, or while this window has not taken its write in yet. (The
    /// font may be held for a moment by whoever else reads it. After ten
    /// seconds of that, the tick reports what it knows anyway.) Once the work
    /// is over, returns its result, and `slot` is empty again.
    fn poll_write<T: Send + 'static>(
        &self,
        slot: &RefCell<Option<WriteTask<T>>>,
    ) -> Option<WriteEnd<T>> {
        let polled = {
            let guard = slot.borrow();
            let job = guard.as_ref()?;
            if job.written.is_some() {
                None
            } else {
                Some(job.task.poll())
            }
        };
        let end = match polled {
            None => None,
            Some(loveletter_font::Polled::Running) => return None,
            Some(loveletter_font::Polled::Done(Ok(Some(loveletter_format::Worked::Written(
                worked,
            ))))) => {
                if let Some(job) = slot.borrow_mut().as_mut() {
                    job.written = Some(worked);
                }
                None
            }
            Some(loveletter_font::Polled::Done(Ok(Some(
                loveletter_format::Worked::Unchanged(extra),
            )))) => Some(WriteEnd::Unchanged(extra)),
            Some(loveletter_font::Polled::Done(Err(e))) => Some(WriteEnd::Failed(e)),
            Some(loveletter_font::Polled::Done(Ok(None)) | loveletter_font::Polled::Stopped) => {
                Some(WriteEnd::Stopped)
            }
        };
        // Work that started on another font lands nowhere here: the window
        // reports where it went and takes nothing in.
        let shown = self
            .session
            .borrow()
            .as_ref()
            .map(|s| s.place().path().to_path_buf());
        let elsewhere = slot.borrow().as_ref().and_then(|job| {
            let landed = end.is_some() || job.written.is_some();
            (landed && shown.as_deref() != Some(job.font.as_path())).then(|| job.font.clone())
        });
        if let Some(font) = elsewhere {
            slot.borrow_mut().take();
            return Some(WriteEnd::Elsewhere(font));
        }
        if end.is_none() {
            self.reload_now();
            let cursor = self.session.borrow().as_ref().map(|s| s.cursor());
            let mut guard = slot.borrow_mut();
            let job = guard.as_mut()?;
            let reached = job
                .written
                .as_ref()
                .is_some_and(|w| cursor.is_some_and(|c| c >= w.cursor));
            job.waited = job.waited.saturating_add(1);
            if !reached && job.waited <= 20 {
                return None;
            }
        } else {
            // The work ended without a write (nothing to change, refused,
            // cancelled), and the caller reports that on the status line.
            // Whatever reached the font meanwhile is taken in first. Otherwise
            // its refresh later in this tick would write the glyph counts over
            // the report.
            self.reload_now();
        }
        let job = slot.borrow_mut().take()?;
        Some(
            end.or(job.written.map(WriteEnd::Written))
                .unwrap_or(WriteEnd::Stopped),
        )
    }

    /// A write is over. A Quit that waited for it goes ahead, once nothing
    /// else is writing.
    fn after_write(&self) {
        let writing = self
            .join_task
            .borrow()
            .as_ref()
            .is_some_and(|j| j.task.committed())
            || self
                .even_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || self
                .balance_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || self
                .compose_stale_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || self
                .auto_kern_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || self
                .auto_kern_vertical_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || self
                .compose_han_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || self
                .pen_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || self.later_edit_running();
        if !writing && self.quit_after_write.take() {
            self.quit();
        }
    }

    /// Pen Advice's Apply: set the chosen pen the way its command sets it, as
    /// one change. A new pen draws every letter again and kerns again what
    /// follows the shapes, which takes seconds on a whole font. So it is
    /// written off the main thread, in a session of its own, while `view`
    /// shows the work. The window follows the write as it follows any other,
    /// and the dialog closes once the write is applied.
    pub fn write_pen(&self, op: Op, view: crate::pen_advice::PenWriting) {
        if self.pen_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            view.failed(tr!("Open or create a font first."));
            return;
        };
        view.start();
        *self.pen_task.borrow_mut() = Some(WriteTask::start(
            place.path().to_path_buf(),
            move |commit, _| place.execute(op, commit),
        ));
        *self.pen_writing.borrow_mut() = Some(view);
    }

    /// The tick: once the pen that Apply wrote is taken in, close the dialog
    /// and report what else the change did (the family, the kerning). When the
    /// write failed, the dialog explains why and is offered again.
    fn poll_pen_write(&self) {
        let Some(end) = self.poll_write(&self.pen_task) else {
            return;
        };
        let view = self.pen_writing.borrow_mut().take();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(view) = view {
                    view.close();
                }
                if let Some(session) = self.session.borrow_mut().as_mut() {
                    session.record_carry(worked.carry, worked.only);
                }
                self.show_pending_carry();
                self.show_rekerned(worked.extra.pairs, worked.extra.waited);
                // A pen that differs from the template's: name the review to
                // run, as the CLI does beside the change.
                let off = self
                    .session
                    .borrow()
                    .as_ref()
                    .and_then(|s| ids::pen_off_template_line(s.font()));
                if let Some(line) = off {
                    self.set_status(&line);
                }
            }
            WriteEnd::Failed(e) => {
                if let Some(view) = view {
                    view.failed(&plain_error(tr!("Could not set the pen"), &e));
                }
            }
            WriteEnd::Elsewhere(font) => {
                self.set_status(&ids::written_elsewhere_line(&font_label(&font)))
            }
            WriteEnd::Unchanged(_) | WriteEnd::Stopped => {
                if let Some(view) = view {
                    view.close();
                }
            }
        }
        self.after_write();
    }

    /// Font › Stop Auto Kern: what `kern auto --off` does. The kerning stops
    /// following the shapes, and the table stays as it is. One undo step.
    pub fn stop_auto_kern(&self) {
        self.popover.popdown();
        if self.with_font(|font| font.auto_kerning.is_none()) != Some(false) {
            return;
        }
        match self.op_execute(
            Op::SetAutoKerning { run: None },
            tr!("Could not stop Auto Kern"),
        ) {
            Ok(()) => self.last_change.set_label(&ids::auto_kern_stopped_line()),
            Err(text) => self.set_status(&text),
        }
    }

    /// Font › Join Letters: what `font join on` or `font join off` does, as
    /// one undo step. Computing the forms takes seconds (and as long again in
    /// each other style of the family, which joins its own letters). So it
    /// runs off the main thread in a session of its own, the way an agent's
    /// command would, while a dialog shows what it is doing and offers Cancel.
    /// The window follows the write as it follows any other, and Undo takes
    /// it back. Setting the box to the state that the font is already in (a
    /// refresh showing it), or setting it while a join is at work, changes
    /// nothing.
    ///
    /// Before the letters join, a dialog shows how ready they are (`font join
    /// readiness`) and offers Convert to Cursive (`font join convert`). On a
    /// font whose joined forms an older Loveletter drew (`joins.stale` in
    /// `font info`), the box would set the letters apart, where the person
    /// most likely wants them drawn again. So the app asks which, instead.
    pub fn set_joining(self: &Rc<Self>, on: bool) {
        if self.join_task.borrow().is_some()
            || self.join_readiness.borrow().is_some()
            || self.with_font(loveletter_font::cursive::is_joined) != Some(!on)
        {
            return;
        }
        self.popover.popdown();
        if !on {
            // Where the forms are stale, or a person edited some by hand, the
            // box would set the letters apart, where the person may want the
            // forms drawn again (their own forms too: `font join on --redraw`).
            // So ask which, in one question, whichever of the two applies.
            let Some((stale, by_hand)) = self.with_font(|f| {
                (
                    loveletter_font::JoinState::of(f).stale(),
                    loveletter_font::cursive::forms_kept_by_hand(f).len(),
                )
            }) else {
                return;
            };
            if stale {
                self.ask_about_stale_joins(by_hand);
            } else if by_hand > 0 {
                self.ask_about_hand_forms(by_hand);
            } else {
                self.start_joining(false, false);
            }
            return;
        }
        // Score the font as it is on disk, so that an agent's change a moment
        // ago counts. Each step of the press is timed under
        // `LOVELETTER_TIMING`, so a slow press shows which step was slow.
        use loveletter_font::timing::{timed, timed_sized};
        timed(
            "join letters press: take in other processes' changes",
            || self.reload_now(),
        );
        let readiness = timed_sized(
            "join letters press: readiness",
            || self.with_font(loveletter_font::join_readiness::readiness),
            |r| match r {
                Some(r) => format!("{} ends", r.ends),
                None => "no font".to_owned(),
            },
        );
        let Some(readiness) = readiness else {
            return;
        };
        let (convert, join, cancel) = (
            Rc::downgrade(self),
            Rc::downgrade(self),
            Rc::downgrade(self),
        );
        let dialog = timed("join letters press: readiness dialog", || {
            crate::join_letters::JoinReadinessDialog::show(
                &self.window,
                &readiness,
                crate::join_letters::ReadinessActions {
                    convert: Box::new(move || {
                        if let Some(shell) = convert.upgrade() {
                            shell.convert_to_cursive();
                        }
                    }),
                    join: Box::new(move || {
                        if let Some(shell) = join.upgrade() {
                            let dialog = shell.join_readiness.borrow_mut().take();
                            shell.start_joining(true, false);
                            if let Some(dialog) = dialog {
                                dialog.close();
                            }
                        }
                    }),
                    cancel: Box::new(move || {
                        if let Some(shell) = cancel.upgrade() {
                            // Join closed the dialog, and the join is at work:
                            // nothing to undo.
                            if shell.join_readiness.borrow_mut().take().is_some() {
                                shell.refresh();
                            }
                        }
                    }),
                },
            )
        });
        *self.join_readiness.borrow_mut() = Some(dialog);
    }

    /// The question that Join Letters asks on a font whose joined forms are
    /// stale. The choices:
    /// - draw them again (`font join on`, which keeps the forms that the
    ///   person edited by hand, `kept_by_hand` of them);
    /// - set the letters apart (`font join off`);
    /// - leave the font as it is (the box goes back to ticked).
    ///
    /// With forms edited by hand, the same question offers Draw Yours Too
    /// (`font join on --redraw`), so the app never asks about the hand forms
    /// twice.
    fn ask_about_stale_joins(self: &Rc<Self>, kept_by_hand: usize) {
        let shell = self.clone();
        let mut answers = vec![
            crate::alert::Answer {
                id: "cancel",
                caption: tr!("Cancel"),
                name: ids::JOIN_STALE_CANCEL,
            },
            crate::alert::Answer {
                id: "apart",
                caption: tr!("Set Apart"),
                name: ids::JOIN_STALE_SET_APART,
            },
        ];
        if kept_by_hand > 0 {
            answers.push(crate::alert::Answer {
                id: "draw-hand-too",
                caption: tr!("Draw Yours Too"),
                name: ids::JOIN_STALE_DRAW_HAND_TOO,
            });
        }
        answers.push(crate::alert::Answer {
            id: "draw",
            caption: tr!("Draw Again"),
            name: ids::JOIN_STALE_DRAW_AGAIN,
        });
        crate::alert::show(
            &self.window,
            &crate::alert::Alert {
                id: ids::JOIN_STALE_ALERT,
                title: &ids::joins_stale_alert_title(),
                detail: &ids::joins_stale_alert_detail(kept_by_hand),
                answers: &answers,
                default: "draw",
                close: "cancel",
                destructive: None,
            },
            move |answer| match answer {
                "draw" => shell.start_joining(true, false),
                "draw-hand-too" => shell.start_joining(true, true),
                "apart" => shell.start_joining(false, false),
                // The press unticked the box, so it follows the font again.
                _ => shell.refresh(),
            },
        );
    }

    /// The question that Join Letters asks on a joined font with forms that a
    /// person edited by hand (`kept_by_hand` of them), where it would
    /// otherwise set the letters apart. The choices:
    /// - draw every form again, the person's too (`font join on --redraw`).
    ///   This is the only way to draw a hand-edited form again, short of
    ///   setting the letters apart and joining them again;
    /// - set the letters apart (`font join off`);
    /// - leave the font as it is (the box goes back to ticked).
    fn ask_about_hand_forms(self: &Rc<Self>, kept_by_hand: usize) {
        let shell = self.clone();
        crate::alert::show(
            &self.window,
            &crate::alert::Alert {
                id: ids::JOIN_HAND_ALERT,
                title: &ids::join_hand_alert_title(kept_by_hand),
                detail: &ids::join_hand_alert_detail(),
                answers: &[
                    crate::alert::Answer {
                        id: "cancel",
                        caption: tr!("Cancel"),
                        name: ids::JOIN_HAND_CANCEL,
                    },
                    crate::alert::Answer {
                        id: "apart",
                        caption: tr!("Set Apart"),
                        name: ids::JOIN_HAND_SET_APART,
                    },
                    crate::alert::Answer {
                        id: "draw",
                        caption: tr!("Draw Again"),
                        name: ids::JOIN_HAND_DRAW_AGAIN,
                    },
                ],
                default: "draw",
                close: "cancel",
                destructive: None,
            },
            move |answer| match answer {
                "draw" => shell.start_joining(true, true),
                "apart" => shell.start_joining(false, false),
                // The press unticked the box, so it follows the font again.
                _ => shell.refresh(),
            },
        );
    }

    /// Convert to Cursive in the Join Letters dialog: what `font join convert`
    /// does, as one undo step. The dialog then shows how ready the font is
    /// now, and the last-change line shows what changed.
    fn convert_to_cursive(&self) {
        let converted = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::join_readiness::convert(session.font(), false)
        };
        let failed = |this: &Shell, e: &Error| {
            this.set_status(&plain_error(tr!("Could not convert the letters"), e));
        };
        let mut c = match converted {
            Ok(c) => c,
            Err(e) => {
                failed(self, &e);
                return;
            }
        };
        let op = c.op.take();
        self.edit(
            move |session| match op {
                Some(op) => session.execute(op).map(|_| ()),
                None => Ok(()),
            },
            move |this, outcome| match outcome {
                Ok(()) => {
                    if let Some(dialog) = this.join_readiness.borrow().as_ref() {
                        dialog.show_readiness(&c.after);
                    }
                    this.set_last_change(&ids::converted_line(
                        c.redrawn.len(),
                        c.before.score,
                        c.after.score,
                    ));
                    this.refresh();
                }
                Err(e) => failed(this, &e),
            },
        );
    }

    /// Join (or set apart) the letters off the main thread, while the dialog
    /// shows what it is doing. The joining reads the capitals in words, as
    /// `font join on` does. Like that command, it keeps the forms that a
    /// person edited by hand, unless `redraw` asks for them to be drawn again
    /// too (`font join on --redraw`).
    fn start_joining(self: &Rc<Self>, on: bool, redraw: bool) {
        if self.join_task.borrow().is_some() {
            return;
        }
        let (place, others) = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let here = session.style();
            let others: Vec<String> = if session.only() {
                Vec::new()
            } else {
                session
                    .styles()
                    .into_iter()
                    .map(|s| s.name)
                    .filter(|name| *name != here)
                    .collect()
            };
            (session.place(), others)
        };
        let task = loveletter_font::CommittingTask::start(move |commit| {
            place.join_letters_with(on, commit, &|font, stop| {
                // The app joins as `font join on --force` does. Before letters that
                // stand apart join, the readiness dialog shows how many of their
                // ends plug in and offers Convert to Cursive. So a person who
                // presses Join there has seen what the CLI's refusal says.
                loveletter_compile::joined_capitals::join_on_read(font, true, redraw, true, stop)
                    .map(|(joining, reading)| {
                        let apart = loveletter_compile::joined_capitals::apart_by_reading(
                            &joining, &reading,
                        );
                        (joining, apart)
                    })
            })
        });
        *self.join_task.borrow_mut() = Some(JoinTask {
            task,
            on,
            others,
            written: None,
            waited: 0,
        });
        // Only one join runs at a time, so the box waits for this one.
        self.join_letters.set_sensitive(false);
        let shell = Rc::downgrade(self);
        let dialog = crate::join_letters::JoinLettersDialog::show(&self.window, on, move || {
            if let Some(shell) = shell.upgrade() {
                shell.cancel_joining();
            }
        });
        *self.join_dialog.borrow_mut() = Some(dialog);
    }

    /// The tick: show what Join Letters is doing. Once it is done, follow
    /// what it wrote, and report how many letters join, and in which other
    /// styles.
    fn poll_joining(&self) {
        let polled = match self.join_task.borrow().as_ref() {
            Some(join) if join.written.is_some() => None,
            Some(join) => {
                let writing = join.task.committed();
                if let Some(dialog) = self.join_dialog.borrow().as_ref() {
                    let others: &[String] = if writing { &join.others } else { &[] };
                    dialog.show_progress(
                        &ids::joining_progress_line(join.on, writing, others),
                        writing,
                    );
                }
                Some(join.task.poll())
            }
            None => return,
        };
        let outcome = match polled {
            None => None,
            Some(loveletter_font::Polled::Running) => return,
            Some(loveletter_font::Polled::Done(Ok(Some(worked)))) => {
                if let Some(join) = self.join_task.borrow_mut().as_mut() {
                    join.written = Some(worked);
                }
                None
            }
            Some(loveletter_font::Polled::Done(other)) => Some(other.map(|_| ())),
            Some(loveletter_font::Polled::Stopped) => Some(Err(loveletter_font::Error::new(
                loveletter_font::ErrorCode::Internal,
                "the work stopped before it was done",
            )
            .with_hint("Look at the font, then choose Join Letters again."))),
        };
        if outcome.is_none() && !self.took_in_join() {
            return;
        }
        let Some(join) = self.join_task.borrow_mut().take() else {
            return;
        };
        self.close_join_dialog();
        match (join.written, outcome) {
            (Some(worked), _) => {
                if let Some(session) = self.session.borrow_mut().as_mut() {
                    session.record_carry(worked.carry, worked.only);
                }
                let (letters, apart, kept_by_hand) = &worked.extra;
                let apart: Vec<(String, String)> = apart
                    .iter()
                    .map(|s| (s.glyph.clone(), s.reason.clone()))
                    .collect();
                self.set_last_change(&ids::joined_apart_line(
                    join.on,
                    *letters,
                    &apart,
                    *kept_by_hand,
                ));
                self.show_pending_carry();
            }
            (None, Some(Err(e))) => {
                self.refresh();
                self.set_status(&plain_error(tr!("Could not join the letters"), &e));
            }
            (None, _) => {
                self.refresh();
                self.set_status(&ids::joining_cancelled_line());
            }
        }
        self.after_write();
    }

    /// Whether this window has taken in the join that its own session wrote,
    /// so that its history position reached the join's. The font may be held
    /// for a moment by whoever else reads it. So the window checks again on
    /// the next tick, rather than report "joined" over a font that it does not
    /// show yet (and have the reload report it again in other words). After
    /// ten seconds of that, it reports what it knows anyway.
    fn took_in_join(&self) -> bool {
        self.reload_now();
        let reached = self.join_task.borrow().as_ref().is_some_and(|join| {
            join.written.as_ref().is_some_and(|w| {
                self.session
                    .borrow()
                    .as_ref()
                    .is_some_and(|s| s.cursor() >= w.cursor)
            })
        });
        let mut task = self.join_task.borrow_mut();
        let Some(join) = task.as_mut() else {
            return true;
        };
        join.waited = join.waited.saturating_add(1);
        reached || join.waited > 20
    }

    /// Cancel in the Join Letters dialog (or Escape, or its close button):
    /// the work stops and the font stays as it was. Once the font is being
    /// written it is too late, and Cancel is grey; the dialog closes when
    /// the write is done.
    fn cancel_joining(&self) {
        let called_off = self
            .join_task
            .borrow()
            .as_ref()
            .is_some_and(|j| j.task.cancel());
        if !called_off {
            return;
        }
        self.join_task.borrow_mut().take();
        self.close_join_dialog();
        // The box goes back to the font's current state.
        self.refresh();
        self.set_status(&ids::joining_cancelled_line());
    }

    fn close_join_dialog(&self) {
        if let Some(dialog) = self.join_dialog.borrow_mut().take() {
            dialog.close();
        }
        self.join_letters.set_sensitive(true);
    }

    /// Quit: the work behind the dialogs is cancelled first (Join Check's
    /// reading, a join not yet writing). A join that is already writing
    /// finishes first. Its dialog shows this, and the app quits once the join
    /// is done (see `poll_joining`).
    pub fn quit(&self) {
        if let Some(view) = self.join_check.borrow().as_ref() {
            view.cancel_legibility();
        }
        // Each task is asked to stop, and one not yet writing is cancelled.
        let writing = [
            self.join_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.even_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.balance_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.compose_stale_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.auto_kern_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.auto_kern_vertical_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.compose_han_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.pen_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            // An edit of this window being written off the main thread is
            // applied first, and the ones queued behind it go with it.
            self.later_edit_running(),
        ];
        if writing.contains(&true) {
            self.quit_after_write.set(true);
            return;
        }
        self.join_task.borrow_mut().take();
        self.close_join_dialog();
        self.even_task.borrow_mut().take();
        self.close_even_dialog();
        self.balance_task.borrow_mut().take();
        self.close_balance_dialog();
        self.compose_stale_task.borrow_mut().take();
        self.close_compose_stale_dialog();
        self.auto_kern_task.borrow_mut().take();
        self.auto_kern_vertical_task.borrow_mut().take();
        self.close_auto_kern_dialog();
        self.compose_han_task.borrow_mut().take();
        self.drop_compose_han();
        self.pen_task.borrow_mut().take();
        if let Some(view) = self.pen_writing.borrow_mut().take() {
            view.close();
        }
        self.cell_menu.unparent();
        // Quit ends the application without closing the window, so the
        // window's own close request never comes.
        keep_window_size(&self.window);
        if let Some(app) = self.window.application() {
            app.quit();
        }
    }

    /// Apply natural variation as asked (`None`: off), as `font variants
    /// on|off` does, in one undo step. Turning it on runs after the variants
    /// were drawn in advance (see `natural_variation::set`), so it takes no
    /// time.
    pub fn apply_variation(
        &self,
        variation: Option<loveletter_font::natural_variation::NaturalVariation>,
    ) {
        self.popover.popdown();
        let varying = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            match variation {
                Some(v) => loveletter_font::natural_variation::variants_on(session.font(), v),
                None => Ok(loveletter_font::natural_variation::variants_off(
                    session.font(),
                )),
            }
        };
        let on = variation.is_some();
        let failed = |this: &Shell, e: &Error| {
            // The box goes back to the font's current state.
            this.refresh();
            this.set_status(&plain_error(tr!("Could not vary the letters"), e));
        };
        let (op, letters) = match varying {
            Ok(v) => (v.op, v.letters.len()),
            Err(e) => {
                failed(self, &e);
                return;
            }
        };
        self.edit(
            move |session| match op {
                Some(op) => session.execute(op).map(|_| ()),
                None => Ok(()),
            },
            move |this, outcome| match outcome {
                Ok(()) => {
                    this.refresh();
                    this.last_change.set_label(&ids::varied_line(on, letters));
                }
                Err(e) => failed(this, &e),
            },
        );
    }

    /// Set a pair by hand, as `kern set` does: the pair (or the named
    /// classes), with the proposals that a hand pair makes where the voice
    /// does not carry them. One undo step. A refusal comes back as a sentence.
    pub fn set_hand_pair(
        &self,
        left: &str,
        right: &str,
        value: f64,
        failed: &str,
    ) -> Result<(), String> {
        let ops = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Err(tr!("Open or create a font first.").into());
            };
            let created = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            loveletter_font::hand_pair_ops(
                session.font(),
                left,
                right,
                value,
                session.actor(),
                created,
            )
            .map_err(|e| plain_error(failed, &e))?
            .0
        };
        let op = match ops.as_slice() {
            [single] => single.clone(),
            _ => Op::Batch {
                label: Some(format!("kern {left} {right} = {value}")),
                ops,
            },
        };
        self.op_execute(op, failed)
    }

    /// Set a column pair by hand, as `kern set --vertical` does: the pair
    /// kerned top to bottom, in one undo step, which `kern auto --vertical`
    /// keeps. A refusal comes back as a sentence.
    pub fn set_vertical_hand_pair(
        &self,
        upper: &str,
        lower: &str,
        value: f64,
        failed: &str,
    ) -> Result<(), String> {
        let op = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Err(tr!("Open or create a font first.").into());
            };
            loveletter_font::vertical_kerning::hand_set_op(session.font(), upper, lower, value)
                .map_err(|e| plain_error(failed, &e))?
                .0
        };
        self.op_execute(op, failed)
    }

    /// The hand pair's change, as `kern set` makes it, built from the font as
    /// it is now. A refusal comes back as a sentence.
    fn hand_pair_op(
        session: &FamilySession,
        left: &str,
        right: &str,
        value: f64,
        failed: &str,
    ) -> Result<Op, String> {
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let ops = loveletter_font::hand_pair_ops(
            session.font(),
            left,
            right,
            value,
            session.actor(),
            created,
        )
        .map_err(|e| plain_error(failed, &e))?
        .0;
        Ok(match ops.as_slice() {
            [single] => single.clone(),
            _ => Op::Batch {
                label: Some(format!("kern {left} {right} = {value}")),
                ops,
            },
        })
    }

    /// [`Self::set_hand_pair`], and also name what else moved: the pairs that
    /// the voice kerned again with the hand pair (`kern set`'s
    /// `rekerned_pairs`), and the history entry that the change made. With
    /// these, the Set Kern Pair dialog can offer to keep only the pair.
    pub fn set_hand_pair_naming_moves(
        &self,
        left: &str,
        right: &str,
        value: f64,
        failed: &str,
    ) -> Result<(Vec<loveletter_font::KernMove>, Option<u64>), String> {
        let outcome = {
            let mut guard = self.session.borrow_mut();
            let Some(session) = guard.as_mut() else {
                return Err(tr!("Open or create a font first.").into());
            };
            let op = Self::hand_pair_op(session, left, right, value, failed)?;
            session.execute(op).and_then(|_| {
                let moved = session.last_rekern_pairs().to_vec();
                let id = session.next_undo_redo()?.0.map(|entry| entry.id);
                Ok((moved, id))
            })
        };
        match outcome {
            Ok(named) => {
                self.show_newest_change();
                self.refresh();
                self.show_rekern();
                Ok(named)
            }
            Err(e) => Err(plain_error(failed, &e)),
        }
    }

    /// Keep Only This Pair: undo the hand pair's change (history entry `id`)
    /// with every pair that it kerned again. Then set the pair again with the
    /// kerning left as it is, as `kern set --no-rekern` does.
    pub fn keep_only_hand_pair(
        &self,
        left: &str,
        right: &str,
        value: f64,
        id: u64,
        failed: &str,
    ) -> Result<(), String> {
        let outcome = {
            let mut guard = self.session.borrow_mut();
            let Some(session) = guard.as_mut() else {
                return Err(tr!("Open or create a font first.").into());
            };
            // Once the change is undone, the font has changed whatever comes
            // next. So the window is refreshed on every way out from here.
            session
                .undo(&[id])
                .map_err(|e| plain_error(failed, &e))
                .and_then(|_| Self::hand_pair_op(session, left, right, value, failed))
                .and_then(|op| {
                    session.set_rekern(false);
                    let outcome = session.execute(op);
                    session.set_rekern(true);
                    outcome.map_err(|e| plain_error(failed, &e))
                })
        };
        self.show_newest_change();
        self.refresh();
        outcome.map(|_| ())
    }

    /// Give every hand pair whose ink runs together in this style back to the
    /// measure, as `kern delete --colliding` does, in one undo step. Nothing
    /// to do when none collides any more.
    pub fn hand_back_colliding_pairs(&self, failed: &str) -> Result<(), String> {
        let op = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Err(tr!("Open or create a font first.").into());
            };
            let collisions = loveletter_font::hand_collisions(session.font())
                .map_err(|e| plain_error(failed, &e))?;
            loveletter_font::hand_back_ops(session.font(), &collisions)
        };
        match op {
            Some(op) => self.op_execute(op, failed),
            None => Ok(()),
        }
    }

    /// Watch the open Kerning Check, so that it follows the font.
    pub fn watch_kerning_check(&self, sheet: &Rc<crate::kerning_check::Sheet>) {
        *self.kerning_check.borrow_mut() = Some(Rc::downgrade(sheet));
    }

    /// Make the Kerning Check read the font again, if it is open.
    fn refresh_kerning_check(&self) {
        let sheet = self
            .kerning_check
            .borrow()
            .as_ref()
            .and_then(std::rc::Weak::upgrade);
        match sheet {
            Some(sheet) => sheet.load(),
            None => *self.kerning_check.borrow_mut() = None,
        }
    }

    /// Font > Space All Glyphs: `font space` over the whole font, by the
    /// rule that it was last spaced by as a whole, as one undo step.
    pub fn space_font(self: &Rc<Self>) {
        let failed = tr!("Could not space the font");
        let Some(worked) = self.with_font(|font| {
            let tightness = font.spacing.map_or(0.6, |run| run.tightness);
            loveletter_font::space_font(
                font,
                loveletter_font::model::SpacingRun { tightness },
                None,
            )
            .map(|spaced| (spaced, tightness))
        }) else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        let (spaced, tightness) = match worked {
            Ok(worked) => worked,
            Err(e) => return self.set_status(&plain_error(failed, &e)),
        };
        let n = spaced.spaced.len();
        if spaced.ops.is_empty() {
            return self.set_status(tr!("Nothing to space: draw or accept glyphs first."));
        }
        let op = Op::Batch {
            label: Some(format!("space {n} glyphs")),
            ops: spaced.ops,
        };
        if let Err(text) = self.op_execute(op, failed) {
            return self.set_status(&text);
        }
        self.set_status(&ids::space_font_line(n, tightness));
    }

    /// Font > Redraw All Glyphs: `font redraw`, off the main thread (drawing a
    /// whole font takes seconds), as one undo step.
    pub fn redraw_font(self: &Rc<Self>) {
        if self.session.borrow().is_none() {
            return self.set_status(tr!("Open or create a font first."));
        }
        let failed = tr!("Could not draw the glyphs again");
        self.set_status(&ids::redraw_font_line(None));
        self.edit_off_main_thread(
            move |session| {
                let redrawn = loveletter_font::redraw::redraw(session.font())?;
                // The glyphs that the whole change leaves different, as `font
                // redraw` counts them.
                let Some(op) = redrawn.op.clone() else {
                    return Ok(0);
                };
                let reply = session.execute(op)?;
                Ok(redrawn.followed(session.font(), &reply).changed.len())
            },
            move |this, outcome| match outcome {
                Ok(changed) => {
                    if changed > 0 {
                        this.refresh();
                    }
                    this.set_status(&ids::redraw_font_line(Some(changed)));
                }
                Err(e) => this.set_status(&plain_error(failed, &e)),
            },
        );
    }

    /// Font > Spacing & Kerning…: the combined window for sidebearings and a
    /// pair's kern, each committing the same op the CLI does.
    pub fn show_spacing(self: &Rc<Self>) {
        self.popover.popdown();
        let (font, glyph) = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            (session.font().clone(), self.editor_field.text().to_string())
        };
        crate::spacing::show(self.clone(), &font, glyph.trim());
    }

    pub fn set_last_change(&self, text: &str) {
        self.last_change.set_label(text);
    }

    /// Name a change of the font on the last-change line, in the words of
    /// the history: who made it and what it did. Every change goes through
    /// here, whether this window made it or another process did, so the line
    /// reads the same as `loveletter history` does for its newest change.
    fn show_change(&self, change: &loveletter_font::Change) {
        self.last_change
            .set_label(&ids::last_change_line(&change.actor, &change.summary));
    }

    /// [`Self::show_change`] for a change that this window wrote straight to
    /// its session, without [`Self::edit`], and for one that took a change
    /// back and made another in its place, which leaves the history as long
    /// as it was: the newest change that the font has applied.
    fn show_newest_change(&self) {
        let newest = self
            .session
            .borrow()
            .as_ref()
            .and_then(|session| session.next_undo_redo().ok()?.0);
        if let Some(entry) = newest {
            self.last_change
                .set_label(&ids::last_change_line(&entry.actor, &entry.summary));
        }
    }

    /// The family's other styles whose kerning does not follow their shapes,
    /// as the line after Auto Kern names them.
    fn other_styles_not_kerned(&self) -> String {
        let rows = self
            .session
            .borrow()
            .as_ref()
            .and_then(|s| s.store().other_styles_kerning().ok())
            .unwrap_or_default();
        ids::other_styles_not_kerned_line(&rows)
    }

    /// The sides of `letter` and its relatives before a change to its
    /// spacing (see `relatives::Watch`).
    pub fn watch_relatives(&self, letter: &str) -> Option<loveletter_font::relatives::Watch> {
        let guard = self.session.borrow();
        let session = guard.as_ref()?;
        Some(loveletter_font::relatives::Watch::before(
            session.font(),
            letter,
        ))
    }

    /// Name on the last-change line the relatives that the change left
    /// behind, as `glyph set-sidebearings` names them in its reply.
    pub fn add_relatives_left_behind(&self, watch: Option<&loveletter_font::relatives::Watch>) {
        let Some(watch) = watch else {
            return;
        };
        let behind = self
            .session
            .borrow()
            .as_ref()
            .map(|s| watch.left_behind(s.font()))
            .unwrap_or_default();
        self.add_to_last_change(&ids::relatives_left_behind_line(&behind));
    }

    /// Add `line` to what the last-change line reads, after a semicolon.
    /// An empty `line` adds nothing.
    fn add_to_last_change(&self, line: &str) {
        if line.is_empty() {
            return;
        }
        let current = self.last_change.label().to_string();
        if current.is_empty() {
            self.last_change.set_label(line);
        } else {
            self.last_change.set_label(&format!("{current}; {line}"));
        }
    }

    /// The reference that the Compare dialog proposes: the target's, if any.
    pub fn compare_path(&self) -> PathBuf {
        self.session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().target.as_ref())
            .and_then(|t| t.reference.clone())
            .map(PathBuf::from)
            .unwrap_or_default()
    }

    /// The proof that the Compare dialog draws under its table: the preview's
    /// text (or its default) in this font over the reference, as `render text
    /// <text> --against <reference>` writes it, and the value that names both
    /// lines.
    pub fn proof_against(&self, reference: &Path) -> loveletter_font::Result<(Scene, String)> {
        let mut text = self.preview_text.text().to_string();
        if text.is_empty() {
            text = ids::PREVIEW_DEFAULT_TEXT.to_owned();
        }
        let guard = self.session.borrow();
        let Some(session) = guard.as_ref() else {
            return Err(Error::new(
                loveletter_font::ErrorCode::Usage,
                "no font is open",
            ));
        };
        let font = session.font();
        let proof = loveletter_compile::proof_against(
            font,
            &text,
            reference,
            &SceneOptions::SHAPE,
            &[],
            None,
        )?;
        let ours = layout_sha(font, &layout_text(font, &text));
        Ok((
            proof.scene,
            ids::proof_value(&ours, &proof.their_layout_sha),
        ))
    }

    /// The distance table that the Compare dialog shows: what `font distance
    /// --against <reference>` prints, with the target's weights, one axis per
    /// line and the total last.
    pub fn distance_table(&self, reference: &Path) -> loveletter_font::Result<String> {
        let guard = self.session.borrow();
        let Some(session) = guard.as_ref() else {
            return Err(Error::new(
                loveletter_font::ErrorCode::Usage,
                "no font is open",
            ));
        };
        let font = session.font();
        let weights = font
            .target
            .as_ref()
            .map(|t| t.weights.clone())
            .unwrap_or_default();
        let distance = loveletter_compile::distance_to(
            font,
            reference,
            &weights,
            loveletter_font::OpticalSize::from_brief(&font.brief),
        )?;
        let lines: Vec<String> = distance
            .axes
            .iter()
            .map(|a| ids::distance_line(&a.quality, a.delta, a.weighted, &a.lever))
            .collect();
        Ok(ids::distance_value(
            &lines,
            distance.total,
            distance.characters,
        ))
    }

    /// Compute the score on a background thread. It builds the font for the
    /// shaping proofs, which takes too long for the main thread. Only one
    /// runs at a time, and a change during a run queues one more.
    fn queue_score(&self) {
        if self.score_pending.borrow().is_some() {
            self.score_dirty.set(true);
            return;
        }
        let job = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let font = session.font().clone();
            let source = session.store().build_path().to_path_buf();
            move || loveletter_compile::score(&font, &source, None, None)
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        *self.score_pending.borrow_mut() = Some(rx);
        self.score_dirty.set(false);
        if self.last_score.borrow().is_none() {
            self.score.set_label(ids::score_pending());
        }
    }

    /// The tick's part of the score: show the line when it arrives.
    fn poll_score(&self) {
        let result = match self.score_pending.borrow().as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(Error::new(
                    loveletter_font::ErrorCode::Internal,
                    tr!("the score stopped without a result"),
                ))),
            },
            None => None,
        };
        let Some(result) = result else {
            return;
        };
        *self.score_pending.borrow_mut() = None;
        match result {
            Ok(score) => {
                self.score.set_label(&score.line);
                *self.last_score.borrow_mut() = Some(score);
            }
            Err(e) => self
                .score
                .set_label(&plain_error(tr!("Could not score the font"), &e)),
        }
        if self.score_dirty.get() {
            self.queue_score();
        }
    }

    /// Put `path` at the top of the recent list and redraw the menu section.
    pub fn remember(self: &Rc<Self>, path: &Path) {
        if let Err(e) = RecentFonts::update(|r| r.add(path)) {
            self.set_status(&plain_error(tr!("Could not update the recent list"), &e));
        }
        self.rebuild_recent();
    }

    /// One button per remembered font, most recent first.
    pub fn rebuild_recent(self: &Rc<Self>) {
        while let Some(child) = self.recent_box.first_child() {
            self.recent_box.remove(&child);
        }
        let recent = RecentFonts::load();
        for (i, path) in recent.fonts.iter().enumerate() {
            let title = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let button = plain_menu_button(&title, &ids::recent_item(i));
            button.set_tooltip_text(Some(&path.display().to_string()));
            let target = path.clone();
            let shell = self.clone();
            button.connect_clicked(move |_| shell.open_path(&target));
            let popover = self.popover.clone();
            button.connect_clicked(move |_| popover.popdown());
            self.recent_box.append(&button);
        }
        self.clear_recent.set_sensitive(!recent.fonts.is_empty());
    }

    /// Where the picture window's commands act: the open font, under the
    /// window's own actor.
    pub fn boxes_place(&self) -> Option<loveletter_format::SessionPlace> {
        self.session.borrow().as_ref().map(|s| s.place())
    }

    /// The picture window, if it is open.
    pub fn boxes_window(&self) -> Option<Rc<crate::boxes::BoxesWindow>> {
        self.boxes.borrow().clone()
    }

    /// Keep the picture window alive for as long as it is open.
    pub fn keep_boxes_window(&self, window: Rc<crate::boxes::BoxesWindow>) {
        *self.boxes.borrow_mut() = Some(window);
    }

    /// Forget it, when it closes.
    pub fn forget_boxes_window(&self) {
        let _ = self.boxes.borrow_mut().take();
    }

    pub fn set_session(&self, mut session: FamilySession) {
        // An edit of this window waits for another process's save. The status
        // line shows the wait, and once the font is free, it goes back to
        // what it showed before. When the wait is given up, the edit's own
        // plain error follows. The shell is reached through a guard, since
        // the session holds the notice, and the shell holds the session.
        let shell = gtk::glib::thread_guard::ThreadGuard::new(self.this.borrow().clone());
        let mut status_before: Option<String> = None;
        session.set_wait_notice(move |notice| {
            let Some(shell) = shell.get_ref().upgrade() else {
                return;
            };
            match notice {
                WaitNotice::Waiting { .. } => {
                    if status_before.is_none() {
                        status_before = Some(shell.status.label().to_string());
                    }
                    shell.set_status(&ids::waiting_for_another_process_line());
                }
                WaitNotice::Over { taken, .. } => {
                    if let Some(before) = status_before.take()
                        && taken
                    {
                        shell.set_status(&before);
                    }
                }
            }
        });
        *self.session.borrow_mut() = Some(session);
        self.last_change.set_label("");
        self.refresh();
    }

    /// Preferences: shown over the main window, one at a time.
    pub fn show_settings(self: &Rc<Self>) {
        let dialog = crate::settings::build(self);
        let shell = self.clone();
        dialog.connect_closed(move |_| {
            shell.settings.borrow_mut().take();
        });
        present_named(&dialog, &self.window);
        *self.settings.borrow_mut() = Some(dialog);
    }

    /// Use the language that `settings.json` and the system ask for now. This
    /// runs on every tick, so `loveletter settings set language` reaches an
    /// open app within a tick. Registered captions change in place. The editor
    /// and Preferences are rebuilt on the same glyph. Other dialogs take the
    /// new language the next time they open.
    pub fn follow_language(self: &Rc<Self>) {
        let wanted = language_in_effect();
        if wanted == loveletter_ui_text::language() {
            return;
        }
        loveletter_ui_text::set_language(wanted);
        crate::captions::recaption_all();
        self.refresh();
        let open = self.settings.borrow_mut().take();
        if let Some(dialog) = open {
            dialog.close();
            self.show_settings();
        }
        let editing = self
            .editor
            .borrow()
            .as_ref()
            .and_then(|e| e.window.is_visible().then(|| e.glyph_name()).flatten());
        // An editor closed earlier is kept to be shown again: drop it too,
        // so the next one opens in the new language.
        if let Some(editor) = self.editor.borrow_mut().take() {
            editor.window.close();
        }
        if let Some(name) = editing {
            self.open_editor(&name);
        }
    }

    /// Open (or bring forward) the editor on the glyph called `name`. A name
    /// that is not in the font yet is created first, so the person can draw it.
    pub fn open_editor(self: &Rc<Self>, name: &str) {
        let missing = match self.session.borrow().as_ref() {
            None => {
                self.set_status(tr!("Open or create a font first."));
                return;
            }
            Some(session) => session.font().glyph(name).is_err(),
        };
        if !missing {
            self.show_editor_on(name);
            return;
        }
        // The glyph is added first, and the editor opens once it is in the
        // font.
        let added = Op::AddGlyph {
            name: name.to_owned(),
            unicodes: Vec::new(),
            advance: 500.0,
        };
        let name = name.to_owned();
        let shell = Rc::downgrade(self);
        self.edit(
            move |session| session.execute(added),
            move |this, outcome| match outcome {
                Ok(_) => {
                    if let Some(shell) = shell.upgrade() {
                        shell.show_editor_on(&name);
                    }
                }
                Err(e) => this.set_status(&plain_error(tr!("Could not add the glyph"), &e)),
            },
        );
    }

    /// The editor on the glyph called `name`, which the font holds.
    fn show_editor_on(self: &Rc<Self>, name: &str) {
        self.refresh();
        if self.editor.borrow().is_none() {
            let editor = crate::editor::Editor::new(self);
            self.catch_up_before_input(&editor.window);
            say_when_active(&editor.window);
            *self.editor.borrow_mut() = Some(editor);
        }
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        {
            let guard = self.session.borrow();
            if let Some(session) = guard.as_ref()
                && let Ok(glyph) = session.font().glyph(name)
            {
                self.editor_filling.set(true);
                editor.show_glyph(session.font(), glyph);
                self.editor_filling.set(false);
            }
        }
        editor.set_status(tr!("Press a point, then use the arrow keys, or drag it."));
        editor.take_keyboard();
        // Now that it is on screen, fill the family controls with the glyph
        // (the refresh above ran before the editor was showing).
        self.refresh_editor();
        self.reveal_in_grid(name);
    }

    /// Scroll the main window's grid to the glyph's cell, so that the cell of
    /// the glyph being edited, or of the first glyph that a change added, is
    /// in view.
    pub fn reveal_in_grid(&self, name: &str) {
        if let Some(index) = self.grid_index(name) {
            self.grid.scroll_to(index, gtk::ListScrollFlags::NONE, None);
        }
    }

    /// Show the glyphs that a change added, from `first` on. Its row goes to
    /// the top of the grid, so that the ones after it are in view too. With a
    /// scroll to the nearest edge instead, the first of a group that ends a
    /// row would sit at the bottom, with the rest below the fold. The grid
    /// scrolls the row into view first, and the frame that lays it out moves
    /// it to the top.
    pub fn reveal_group_in_grid(&self, first: &str) {
        let Some(index) = self.grid_index(first) else {
            return;
        };
        self.grid.scroll_to(index, gtk::ListScrollFlags::NONE, None);
        let id = ids::glyph_cell(first);
        let frames = std::cell::Cell::new(0u8);
        self.grid.add_tick_callback(move |grid, _| {
            frames.set(frames.get().saturating_add(1));
            let laid_out = grid_cell(grid, &id).filter(|c| c.width() > 0 && c.height() > 0);
            let Some(cell) = laid_out else {
                return if frames.get() < 30 {
                    gtk::glib::ControlFlow::Continue
                } else {
                    gtk::glib::ControlFlow::Break
                };
            };
            if let Some(bounds) = cell.compute_bounds(grid)
                && let Some(vertical) = grid.vadjustment()
            {
                vertical.set_value(vertical.value() + f64::from(bounds.y()));
            }
            gtk::glib::ControlFlow::Break
        });
    }

    /// Where the glyph's cell stands in the grid.
    fn grid_index(&self, name: &str) -> Option<u32> {
        let index = self
            .grid_cells
            .borrow()
            .iter()
            .position(|c| c.name == name)?;
        u32::try_from(index).ok()
    }

    /// After any change, make the editor show the glyph as it now is, or hide
    /// the editor if the glyph is gone.
    fn refresh_editor(&self) {
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        if !editor.window.is_visible() {
            return;
        }
        let Some(name) = editor.glyph_name() else {
            return;
        };
        let guard = self.session.borrow();
        match guard
            .as_ref()
            .and_then(|s| s.font().glyph(&name).ok().map(|g| (s.font(), g)))
        {
            Some((font, glyph)) => {
                self.editor_filling.set(true);
                editor.show_glyph(font, glyph);
                if let Some(session) = guard.as_ref() {
                    editor.show_family(
                        session.styles().len() > 1,
                        session.overridden().contains(&name),
                        session.only(),
                    );
                }
                self.editor_filling.set(false);
            }
            None => editor.window.set_visible(false),
        }
    }

    /// One editor move, as one recorded op.
    pub fn editor_commit(&self, name: &str, moved: loveletter_font::Moved) {
        let op = match moved {
            loveletter_font::Moved::Strokes(strokes) => Op::SetStrokes {
                glyph: name.to_owned(),
                strokes,
            },
            loveletter_font::Moved::Outline(outline) => Op::SetOutline {
                glyph: name.to_owned(),
                outline,
            },
        };
        self.editor_execute(op);
    }

    fn editor_execute(&self, op: Op) {
        self.editor_execute_built(tr!("Could not change the glyph"), |_| Ok(op));
    }

    /// [`Self::editor_execute`] an op computed from the font as it is on
    /// disk (see `Session::execute_built`).
    fn editor_execute_built(
        &self,
        failed: &str,
        build: impl FnOnce(&loveletter_font::Font) -> loveletter_font::Result<Op> + Send + 'static,
    ) {
        let failed = failed.to_owned();
        self.edit(
            move |session| session.execute_built(build),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_carry();
                    this.show_rekern();
                }
                Err(e) => this.editor_status(&plain_error(&failed, &e)),
            },
        );
    }

    /// After an edit, show on the last-change line the pairs that it kerned
    /// again. Where the kerning waits for Auto Kern, show that the table
    /// stayed as it is.
    fn show_rekern(&self) {
        // An edit that was written off the main thread kerned in its own
        // session; the window's session kerned nothing for it.
        let (pairs, waited) = self.landed_rekern.get().unwrap_or_else(|| {
            self.session
                .borrow()
                .as_ref()
                .map(|s| (s.last_rekern(), s.kerning_waited()))
                .unwrap_or((0, false))
        });
        self.show_rekerned(pairs, waited);
    }

    /// Make an edit of this window: `work` on the open session (an op
    /// executed, a change undone), then `then` with its result. The font is
    /// nearly always free, and then both run here and now.
    ///
    /// When another process holds the font (an agent mid-save), `work` goes
    /// to a session of its own off the main thread. That session waits until
    /// the hold ends and then writes, the way an agent's command would.
    /// Meanwhile the window keeps responding, and its status line reports
    /// that the font is held. `then` runs once the window has taken the edit
    /// in. What the edit kerned again and carried to other styles is shown as
    /// for an edit made in place. An edit made while another waits is queued
    /// behind it, in order. Without a font, nothing happens.
    fn edit<R: Send + 'static>(
        &self,
        work: impl FnOnce(&mut FamilySession) -> loveletter_font::Result<R> + Send + 'static,
        then: impl FnOnce(&Shell, loveletter_font::Result<R>) + 'static,
    ) {
        let place = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let free = self.later_edits.borrow().is_empty() && font_is_free(session);
            if free { None } else { Some(session.place()) }
        };
        let Some(place) = place else {
            let (outcome, change) = {
                let mut guard = self.session.borrow_mut();
                let Some(session) = guard.as_mut() else {
                    return;
                };
                let before = session.cursor();
                let outcome = work(session);
                (outcome, session.change_since(before).ok().flatten())
            };
            // The line names the change before `then` adds what it knows
            // (the pairs kerned again, the styles reached) or writes a
            // fuller line of its own.
            if let Some(change) = change {
                self.show_change(&change);
            }
            then(self, outcome);
            return;
        };
        self.edit_later(place, work, then, true);
    }

    /// [`Self::edit`] for a dialog that needs an answer at once: `work`, then
    /// `done` with its result, as [`Self::edit`] runs them. What `done`
    /// returns comes back when the edit was made here and now. When the font
    /// is held and the edit is queued, `Ok(())` comes back at once (the dialog
    /// may close: the edit is as good as made). The status line then reports
    /// that the font is held, and a refusal is reported through `report` once
    /// the edit is applied.
    fn edit_told<R: Send + 'static, E: 'static>(
        &self,
        work: impl FnOnce(&mut FamilySession) -> loveletter_font::Result<R> + Send + 'static,
        done: impl FnOnce(&Shell, loveletter_font::Result<R>) -> Result<(), E> + 'static,
        report: impl FnOnce(&Shell, E) + 'static,
    ) -> Result<(), E> {
        let now: Rc<RefCell<Option<Result<(), E>>>> = Rc::new(RefCell::new(None));
        let later = Rc::new(std::cell::Cell::new(false));
        let (told, taken_on) = (now.clone(), later.clone());
        self.edit(work, move |this, outcome| {
            let came_to = done(this, outcome);
            if taken_on.get() {
                if let Err(e) = came_to {
                    report(this, e);
                }
            } else {
                *told.borrow_mut() = Some(came_to);
            }
        });
        let came_to = now.borrow_mut().take();
        match came_to {
            Some(came_to) => came_to,
            None => {
                later.set(true);
                Ok(())
            }
        }
    }

    /// [`Self::edit`] for work that always takes seconds (a rebuild written
    /// whole). It runs off the main thread from the start, behind the edits
    /// already waiting, under a dialog of its own that shows what it is
    /// doing. The status line is left alone.
    pub fn edit_off_main_thread<R: Send + 'static>(
        &self,
        work: impl FnOnce(&mut FamilySession) -> loveletter_font::Result<R> + Send + 'static,
        then: impl FnOnce(&Shell, loveletter_font::Result<R>) + 'static,
    ) {
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        self.edit_later(place, work, then, false);
    }

    /// Queue `work` on a session of its own at `place` (see [`Self::edit`]).
    fn edit_later<R: Send + 'static>(
        &self,
        place: loveletter_format::SessionPlace,
        work: impl FnOnce(&mut FamilySession) -> loveletter_font::Result<R> + Send + 'static,
        then: impl FnOnce(&Shell, loveletter_font::Result<R>) + 'static,
        says_held: bool,
    ) {
        // The work's result travels back on a channel of its own, so the
        // queue can hold edits of every kind.
        let (send, outcome) = std::sync::mpsc::channel();
        let write = move || {
            // The session waits for the hold to end, however long it lasts.
            // An edit that the person made is never refused for having
            // waited, and the status line reports that the font is held
            // meanwhile.
            let mut session = match place.open_waiting_out_holds() {
                Ok(session) => session,
                Err(e) => {
                    let _ = send.send(Err(e));
                    return None;
                }
            };
            let done = work(&mut session);
            let landed = done.is_ok().then(|| Landed {
                cursor: session.cursor(),
                carry: session.take_carry(),
                only: session.take_only(),
                rekerned: session.last_rekern(),
                kerning_waited: session.kerning_waited(),
            });
            let _ = send.send(done);
            landed
        };
        // A write that ended without a result (it stopped on a fault) is
        // reported as the edit's failure, the way a refusal is. It is never
        // dropped silently.
        let then = move |this: &Shell| {
            let done = outcome.try_recv().unwrap_or_else(|_| {
                Err(loveletter_font::Error::new(
                    loveletter_font::ErrorCode::Internal,
                    tr!("the change stopped before it was written"),
                )
                .with_hint(tr!("Make the change again.")))
            });
            then(this, done);
        };
        self.later_edits.borrow_mut().push_back(LaterEdit {
            write: Some(Box::new(write)),
            task: None,
            landed: None,
            waited: 0,
            then: Some(Box::new(then)),
            says_held,
        });
        if says_held {
            self.show_font_held();
        }
        self.poll_later_edits();
    }

    /// The tick: start the edit at the front of the queue when none runs.
    /// Once its write is done and this window has taken it in, run what the
    /// action left to do, and start the next. (The window has taken the write
    /// in when its history position reached the write's. After ten seconds of
    /// checking, it goes on anyway.) The status line reports that the font is
    /// held from the first queued edit until the last is applied. Then it
    /// shows what it showed before.
    fn poll_later_edits(&self) {
        loop {
            let polled = {
                let mut queue = self.later_edits.borrow_mut();
                let Some(front) = queue.front_mut() else {
                    return;
                };
                if let Some(write) = front.write.take() {
                    front.task = Some(loveletter_font::BackgroundTask::start(move |_| write()));
                }
                match (&front.landed, &front.task) {
                    (Some(_), _) => None,
                    (None, Some(task)) => Some(task.poll()),
                    (None, None) => Some(loveletter_font::Polled::Stopped),
                }
            };
            match polled {
                Some(loveletter_font::Polled::Running) => return,
                Some(loveletter_font::Polled::Done(Some(landed))) => {
                    if let Some(front) = self.later_edits.borrow_mut().front_mut() {
                        front.landed = Some(landed);
                    }
                }
                // Refused, or ended without a result: nothing to take in.
                Some(loveletter_font::Polled::Done(None) | loveletter_font::Polled::Stopped)
                | None => {}
            }
            let landed_at = self
                .later_edits
                .borrow()
                .front()
                .and_then(|e| e.landed.as_ref().map(|l| l.cursor));
            if let Some(at) = landed_at {
                self.reload_now();
                let reached = self
                    .session
                    .borrow()
                    .as_ref()
                    .is_some_and(|s| s.cursor() >= at);
                let mut queue = self.later_edits.borrow_mut();
                let Some(front) = queue.front_mut() else {
                    return;
                };
                front.waited = front.waited.saturating_add(1);
                if !reached && front.waited <= LANDING_LOOKS {
                    return;
                }
            }
            let Some(edit) = self.later_edits.borrow_mut().pop_front() else {
                return;
            };
            if let Some(landed) = edit.landed {
                if let Some(session) = self.session.borrow_mut().as_mut() {
                    session.record_carry(landed.carry, landed.only);
                }
                self.landed_rekern
                    .set(Some((landed.rekerned, landed.kerning_waited)));
            }
            self.show_font_free();
            if let Some(then) = edit.then {
                then(self);
            }
            self.landed_rekern.set(None);
            let next_says_held = self.later_edits.borrow().front().map(|next| next.says_held);
            match next_says_held {
                Some(true) => self.show_font_held(),
                Some(false) => {}
                None => {
                    self.after_write();
                    return;
                }
            }
        }
    }

    /// Make the status line report that the font is held, until
    /// [`Self::show_font_free`].
    fn show_font_held(&self) {
        let mut before = self.status_before_wait.borrow_mut();
        if before.is_none() {
            *before = Some(self.status.label().to_string());
        }
        drop(before);
        self.set_status(&ids::waiting_for_another_process_line());
    }

    /// Make the status line show what it showed before the font was held.
    fn show_font_free(&self) {
        if let Some(before) = self.status_before_wait.borrow_mut().take() {
            self.set_status(&before);
        }
    }

    /// Whether an edit of this window is being written off the main
    /// thread right now (see [`Self::edit`]).
    fn later_edit_running(&self) -> bool {
        self.later_edits
            .borrow()
            .front()
            .is_some_and(|e| e.write.is_none() && e.landed.is_none())
    }

    /// [`Self::show_rekern`] for an edit written in a session of its own: show
    /// how many pairs it kerned again, and whether the kerning waited.
    fn show_rekerned(&self, pairs: usize, waited: bool) {
        if pairs == 0 && !waited {
            return;
        }
        let line = if waited {
            ids::kerning_waited_line()
        } else {
            ids::rekerned_line(pairs)
        };
        let current = self.last_change.label().to_string();
        self.last_change.set_label(&if current.is_empty() {
            line
        } else {
            format!("{current}; {line}")
        });
    }

    /// File › Import Font…, once the import has written the new font: open it
    /// here. (The dialog runs the import, what `font import-ttf` does, off the
    /// main thread.)
    pub fn imported_font(self: &Rc<Self>, imported: &loveletter_compile::ImportedTo) {
        self.open_path(&imported.designspace);
        self.set_last_change(&ids::imported_line(imported.glyphs, imported.pairs));
    }

    /// The open font as it is now, for work that reads it off the main
    /// thread.
    pub fn font_now(&self) -> Option<loveletter_font::Font> {
        loveletter_font::timing::timed("copy the open font", || {
            self.session.borrow().as_ref().map(|s| s.font().clone())
        })
    }

    /// Run `f` on the open style's session. Rebuild reads the session's
    /// history and place, and writes its rebuild there, the way `font rebuild`
    /// does. The caller refreshes once it has changed the font.
    pub fn with_session<R>(&self, f: impl FnOnce(&mut FamilySession) -> R) -> Option<R> {
        self.session.borrow_mut().as_mut().map(f)
    }

    /// The voice that the Voice dialog shows: what `kern voice show` prints.
    /// That is the numbers that the font is kerned in (the fitted ones when
    /// the voice is fitted from its hand pairs), and where they come from. A
    /// font whose hand pairs cannot be read shows the measure's own voice.
    pub fn voice_now(&self) -> Option<(loveletter_font::Voice, String)> {
        let guard = self.session.borrow();
        let font = guard.as_ref()?.font();
        let (voice, source) = loveletter_font::effective_voice(font).unwrap_or((
            font.voice.unwrap_or_default(),
            loveletter_font::VoiceSource::Plain,
        ));
        Some((voice, ids::voice_line(source)))
    }

    /// Who kerned the hand pairs, as `kern marks` lists them, for the Voice
    /// dialog, and whether an agent's pair waits for the person's review.
    pub fn voice_marks_now(&self) -> (String, bool) {
        let guard = self.session.borrow();
        let Some(session) = guard.as_ref() else {
            return (String::new(), false);
        };
        let marks = loveletter_font::kern_marks::kern_marks(session.font());
        (ids::voice_marks_line(&marks), marks.kept_apart > 0)
    }

    /// Font › Kerning Voice… Teach the Voice: `kern marks --teach`. Every pair
    /// that an agent kerned is marked as the person's, in one undo step.
    pub fn teach_voice(&self) -> Result<(), String> {
        let op = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Ok(());
            };
            loveletter_font::kern_marks::teach_all_op(session.font(), ACTOR)
                .map_err(|e| plain_error(tr!("Could not teach the voice"), &e))?
        };
        match op {
            Some(op) => self
                .glyph_execute(op)
                .map_err(|e| plain_error(tr!("Could not teach the voice"), &e)),
            None => Ok(()),
        }
    }

    /// Font › Kerning Voice… Set or Reset: `kern voice set` / `kern voice reset`.
    pub fn set_voice(&self, voice: Option<loveletter_font::Voice>) -> Result<(), String> {
        if let Some(v) = &voice {
            v.validate()
                .map_err(|e| plain_error(tr!("Could not set the voice"), &e))?;
        }
        self.glyph_execute(Op::SetVoice { voice })
            .map_err(|e| plain_error(tr!("Could not set the voice"), &e))
    }

    /// After an edit that travelled to other styles, show on the last-change
    /// line which styles took it and which kept their own drawing.
    fn show_carry(&self) {
        if let Some(line) = self.take_carry_line() {
            self.add_to_last_change(&line);
        }
    }

    /// The last edit's carry, taken once: `None` when it reached no other
    /// style and none kept its own drawing.
    fn take_carry_line(&self) -> Option<String> {
        let (carry, kept_here) = {
            let mut guard = self.session.borrow_mut();
            let session = guard.as_mut()?;
            let carry = session.take_carry();
            // A shared edit kept in this style under "This style only".
            let kept_here = (session.take_only() && session.styles().len() > 1)
                .then(|| ids::only_line(&session.style()));
            (carry, kept_here)
        };
        if carry.is_empty() {
            return kept_here;
        }
        let reached: Vec<String> = carry
            .iter()
            .filter(|c| c.carried)
            .map(|c| c.style.clone())
            .collect();
        let kept: Vec<(String, String)> = carry
            .iter()
            .flat_map(|c| c.kept.iter().map(|k| (c.style.clone(), k.glyph.clone())))
            .collect();
        (!reached.is_empty() || !kept.is_empty()).then(|| ids::carried_line(&reached, &kept))
    }

    /// An edit made from a menu or sheet travels too. Whatever the action
    /// wrote on the last-change line, the tick adds where the edit went.
    fn show_pending_carry(&self) {
        let Some(line) = self.take_carry_line() else {
            return;
        };
        let current = self.last_change.label().to_string();
        if current.is_empty() {
            self.last_change.set_label(&line);
        } else {
            self.last_change.set_label(&format!("{current}; {line}"));
        }
    }

    /// Make the style switcher list the family's styles, with the open one
    /// chosen. The switcher is off in a family of one.
    fn rebuild_style_names(&self) {
        let (names, current): (Vec<String>, String) = {
            let guard = self.session.borrow();
            match guard.as_ref() {
                Some(session) => (
                    session.styles().into_iter().map(|s| s.name).collect(),
                    session.style(),
                ),
                None => (Vec::new(), String::new()),
            }
        };
        let listed: Vec<String> = (0..self.style_names.n_items())
            .filter_map(|i| self.style_names.string(i))
            .map(|s| s.to_string())
            .collect();
        self.style_filling.set(true);
        if listed != names {
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            self.style_names
                .splice(0, self.style_names.n_items(), &refs);
        }
        if let Some(index) = names.iter().position(|n| *n == current) {
            self.style_switch.set_selected(index as u32);
        }
        self.style_switch.set_sensitive(names.len() > 1);
        // The scope controls follow the session: off in a family of one, and
        // the caption only while edits stay in the open style.
        let in_family = names.len() > 1;
        let only = in_family && self.session.borrow().as_ref().is_some_and(|s| s.only());
        self.style_only.set_sensitive(in_family);
        self.style_only.set_active(only);
        self.edit_scope.set_label(&if only {
            ids::edit_scope_line(&current)
        } else {
            String::new()
        });
        // A family of one has no style to switch to and no scope to choose.
        // So the three controls are hidden, and the preview line takes their
        // room. A second style brings them back.
        self.style_switch.set_visible(in_family);
        self.style_only.set_visible(in_family);
        self.edit_scope.set_visible(in_family);
        self.style_filling.set(false);
    }

    /// The family's designspace and style names (the first style first),
    /// and the style shown now; `None` when no font is open.
    pub fn family_now(&self) -> Option<(std::path::PathBuf, Vec<String>, String)> {
        let guard = self.session.borrow();
        let session = guard.as_ref()?;
        let path = session.store().designspace_path()?.to_path_buf();
        let styles = loveletter_format::UfoStore::family_styles(&path)
            .map(|s| s.into_iter().map(|s| s.name).collect())
            .unwrap_or_default();
        Some((path, styles, session.style().to_owned()))
    }

    /// Font › Names and Licence… with "Rename the style's files too", in a
    /// family. Whatever else the sheet set is stored first. A new
    /// style name renames the style everywhere it is named (the designspace,
    /// its files), as `font set-info --files` does. The app then reopens the
    /// style where it now lives. `None` when the font is not a style of a
    /// family, or the style keeps its name.
    pub fn rename_family_style(
        &self,
        info: &loveletter_font::FontInfo,
    ) -> Option<loveletter_font::Result<()>> {
        let style = info.style_name.as_str();
        let (ds, current, actor) = {
            let guard = self.session.borrow();
            let session = guard.as_ref()?;
            let current = session.font().info.clone();
            let ds = session
                .store()
                .style_rename_target(&current.style_name, style)?;
            (ds, current, session.actor().to_owned())
        };
        // What the sheet set besides the style's name is one change. The
        // files then move, and the window opens the style under its new
        // name. When another process holds the font, the rename is queued:
        // it returns `Ok` at once and is applied as soon as the font is free
        // (see [`Self::edit_told`]).
        let before_rename = loveletter_font::FontInfo {
            style_name: current.style_name.clone(),
            ..info.clone()
        };
        let (renamed_from, renamed_to) = (current.style_name.clone(), style.to_owned());
        Some(self.edit_told(
            move |session| {
                if before_rename != current {
                    session.execute(Op::SetInfo {
                        info: before_rename,
                    })?;
                }
                loveletter_format::UfoStore::rename_style(
                    &ds,
                    &current.style_name,
                    &renamed_to,
                    &actor,
                )?;
                Ok((ds, renamed_to))
            },
            move |this, outcome| {
                let (ds, renamed_to) = outcome?;
                this.open_style(&ds, Some(renamed_to.trim()))?;
                this.set_last_change(&trf!(
                    "Renamed the style {} to {}",
                    renamed_from,
                    renamed_to.trim()
                ));
                Ok(())
            },
            |this, e| this.set_status(&plain_error(tr!("Could not rename the font"), &e)),
        ))
    }

    /// Open the style `name` of the family at `path` in place of the one
    /// shown, keeping the edit scope; the switcher follows.
    fn open_style(&self, path: &Path, name: Option<&str>) -> loveletter_font::Result<()> {
        let only = self.session.borrow().as_ref().is_some_and(|s| s.only());
        let mut session = FamilySession::open(path, name, ACTOR)?;
        session.set_only(only);
        self.set_session(session);
        Ok(())
    }

    /// After Add Style: show the new style and report it.
    pub fn show_added_style(&self, path: &Path, name: &str, weight: Option<u16>) {
        match self.open_style(path, Some(name)) {
            Ok(()) => self.set_last_change(&match weight {
                Some(w) => trf!("Added the style {}, drawn at weight {}", name, w),
                None => trf!("Added the style {}", name),
            }),
            Err(e) => self.set_status(&plain_error(tr!("Could not open the style"), &e)),
        }
    }

    /// Font > Remove Style…: ask, then take the shown style out of the family
    /// as `font remove-style` does. This is one change in the family's history,
    /// which the first style shows, so Edit > Undo puts the style back.
    pub fn ask_remove_style(self: &Rc<Self>) {
        let Some((path, styles, current)) = self.family_now() else {
            self.set_status(tr!("Open or create a font to add a style to it."));
            return;
        };
        if styles
            .first()
            .is_none_or(|first| first.eq_ignore_ascii_case(&current))
        {
            self.set_status(tr!(
                "The first style cannot be removed: the others are drawn from it."
            ));
            return;
        }
        let shell = self.clone();
        crate::alert::show(
            &self.window,
            &crate::alert::Alert {
                id: ids::REMOVE_STYLE_ALERT,
                title: &trf!("Remove the style {} from the family?", current),
                detail: tr!(
                    "Its files wait in the family's history folder; Edit > Undo puts the style back."
                ),
                answers: &[
                    crate::alert::Answer {
                        id: "cancel",
                        caption: tr!("Cancel"),
                        name: ids::REMOVE_STYLE_CANCEL,
                    },
                    crate::alert::Answer {
                        id: "remove",
                        caption: tr!("Remove"),
                        name: ids::REMOVE_STYLE_CONFIRM,
                    },
                ],
                // Return keeps the style: a destructive answer is never the
                // default (GNOME HIG).
                default: "cancel",
                close: "cancel",
                destructive: Some("remove"),
            },
            move |answer| {
                if answer == "remove" {
                    match loveletter_format::UfoStore::remove_style(&path, &current, ACTOR) {
                        Ok(_) => match shell.open_style(&path, None) {
                            Ok(()) => shell.set_last_change(&trf!("Removed the style {}", current)),
                            Err(e) => {
                                shell.set_status(&plain_error(tr!("Could not open the style"), &e))
                            }
                        },
                        Err(e) => {
                            shell.set_status(&plain_error(tr!("Could not remove the style"), &e))
                        }
                    }
                }
            },
        );
    }

    /// The style switcher: open the chosen style of the family in place of
    /// the open one. The editor stays on its glyph and follows; the scope
    /// (this style only) carries over.
    pub fn switch_style(&self) {
        if self.style_filling.get() {
            return;
        }
        let Some(name) = self
            .style_names
            .string(self.style_switch.selected())
            .map(|s| s.to_string())
        else {
            return;
        };
        let (path, only) = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            if session.style() == name {
                return;
            }
            let Some(path) = session.store().designspace_path() else {
                return;
            };
            (path.to_path_buf(), session.only())
        };
        match FamilySession::open(&path, Some(&name), ACTOR) {
            Ok(mut session) => {
                session.set_only(only);
                self.set_session(session);
            }
            Err(e) => {
                self.set_status(&plain_error(tr!("Could not open the style"), &e));
                self.rebuild_style_names();
            }
        }
    }

    /// "This style only": the open style keeps the editor's next edits to
    /// itself, as `--only` does. When it is off, skeleton edits reach the
    /// family.
    pub fn editor_style_only(&self) {
        if self.editor_filling.get() {
            return;
        }
        let only = self
            .editor
            .borrow()
            .as_ref()
            .is_some_and(|e| e.style_only_on());
        self.set_scope_only(only);
    }

    /// "This style only" in the main window: the same scope as the editor's
    /// checkbox, so a person editing from menus can change it there.
    pub fn main_style_only(&self, only: bool) {
        if self.style_filling.get() {
            return;
        }
        self.set_scope_only(only);
    }

    /// Set one scope for every edit; both checkboxes and the caption follow.
    fn set_scope_only(&self, only: bool) {
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.set_only(only);
        }
        self.refresh();
    }

    /// Match Family: draw the editor's glyph the family's way again in the
    /// open style, as `glyph match-family` does; this style alone.
    pub fn editor_match_family(&self) {
        let Some(name) = self.editor.borrow().as_ref().and_then(|e| e.glyph_name()) else {
            return;
        };
        let op = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            session
                .first_style()
                .ok_or_else(|| {
                    loveletter_font::Error::new(
                        loveletter_font::ErrorCode::Validation,
                        "say which style to bring back to the family",
                    )
                })
                .and_then(|first| {
                    loveletter_font::family::match_family(&first, session.font(), &name)
                })
        };
        let failed = |this: &Shell, e: &Error| {
            this.editor_status(&plain_error(tr!("Could not change the glyph"), e));
        };
        let op = match op {
            Ok(op) => op,
            Err(e) => {
                failed(self, &e);
                return;
            }
        };
        self.edit(
            move |session| {
                // Matching the family is an edit to this style alone.
                let only = session.only();
                session.set_only(true);
                let done = session.execute(op);
                session.set_only(only);
                done
            },
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                }
                Err(e) => failed(this, &e),
            },
        );
    }

    pub fn notes_view(&self) -> Option<Rc<crate::notes::NotesView>> {
        self.notes.borrow().clone()
    }

    pub fn set_notes_view(&self, view: Option<Rc<crate::notes::NotesView>>) {
        *self.notes.borrow_mut() = view;
    }

    /// The choices a new note may be about: the glyph in the editor (or
    /// named in the main window), its selected point and marked region, and
    /// the preview's text.
    fn note_targets(&self) -> Vec<(String, NoteTarget)> {
        let mut out = Vec::new();
        let guard = self.session.borrow();
        let Some(session) = guard.as_ref() else {
            return out;
        };
        let font = session.font();
        let editor = self
            .editor
            .borrow()
            .clone()
            .filter(|e| e.window.is_visible());
        let glyph = editor
            .as_ref()
            .and_then(|e| e.glyph_name())
            .or_else(|| Some(self.editor_field.text().to_string()))
            .filter(|g| font.glyph(g).is_ok());
        if let Some(glyph) = glyph {
            out.push((
                ids::note_target_glyph(&glyph),
                NoteTarget::Glyph {
                    glyph: glyph.clone(),
                },
            ));
            if let Some(editor) = editor.as_ref() {
                if let Some(handle) = editor.selected_handle() {
                    out.push((
                        ids::note_target_handle(&handle, &glyph),
                        NoteTarget::Handle {
                            glyph: glyph.clone(),
                            handle,
                        },
                    ));
                }
                if let Some(r) = editor.marked_region() {
                    out.push((
                        ids::note_target_region(r.x0, r.y0, r.width(), r.height(), &glyph),
                        NoteTarget::Region {
                            glyph,
                            x: r.x0.round(),
                            y: r.y0.round(),
                            width: r.width().round(),
                            height: r.height().round(),
                        },
                    ));
                }
            }
        }
        let text = self.preview_text.text().to_string();
        if !text.trim().is_empty() {
            out.push((
                ids::note_target_text(&text),
                loveletter_font::notes::text_run(font, &text),
            ));
            // The text that was selected when Notes opened, then each word on
            // its own, so that a note can be about part of the preview without
            // a pointer.
            let selection = self.notes_view().and_then(|v| v.selection());
            if let Some(selected) = selection.filter(|s| s.trim() != text.trim()) {
                out.push((
                    ids::note_target_selection(&selected),
                    loveletter_font::notes::text_run(font, &selected),
                ));
            }
            let words = loveletter_font::notes::word_runs(font, &text);
            if words.len() > 1 {
                for (word, target) in words {
                    if !out.iter().any(|(_, t)| *t == target) {
                        out.push((ids::note_target_word(&word), target));
                    }
                }
            }
        }
        out
    }

    /// The preview's selected text, if anything is selected in it.
    pub fn preview_selected_text(&self) -> Option<String> {
        let (start, end) = self.preview_text.selection_bounds()?;
        let selected = self.preview_text.chars(start, end).to_string();
        let selected = selected.trim();
        // Focusing the field selects all of its text. That is not a person
        // choosing part of it, and the whole text is offered on its own.
        if selected.is_empty() || selected == self.preview_text.text().trim() {
            return None;
        }
        Some(selected.to_owned())
    }

    /// The region marked on the open editor's canvas, if any.
    pub fn editor_marked_region(&self) -> Option<kurbo::Rect> {
        self.editor
            .borrow()
            .as_ref()
            .filter(|e| e.window.is_visible())
            .and_then(|e| e.marked_region())
    }

    /// A note's pin on the canvas was pressed, or reached with N and opened
    /// with Return: open Notes with that note chosen.
    pub fn editor_open_note(self: &Rc<Self>, id: u64) {
        crate::notes::show(self.clone());
        if let Some(view) = self.notes_view() {
            view.choose_id(id);
        }
        self.refresh_notes_view();
    }

    /// Move placed mark `index` of `glyph` by `delta` font units: a drag or
    /// an arrow key on the canvas, one recorded op.
    pub fn editor_nudge_mark(&self, glyph: &str, index: usize, delta: (f64, f64)) {
        // The op states where the mark ends up, so it is computed from the
        // font as it is on disk, under the lock. Otherwise the op would
        // overwrite an agent's change since the last tick (an undo).
        let glyph = glyph.to_owned();
        self.editor_execute_built(tr!("Could not move the mark"), move |font| {
            loveletter_font::shapes::nudge_placement_op(font, &glyph, index, delta)
        });
    }

    /// Scale placed mark `index` of `glyph` by `scale_by` and turn it by
    /// `rotate_by` degrees about its origin: a key or a handle drag on the
    /// canvas, one recorded op.
    pub fn editor_turn_mark(&self, glyph: &str, index: usize, scale_by: f64, rotate_by: f64) {
        let glyph = glyph.to_owned();
        self.editor_execute_built(tr!("Could not scale or turn the mark"), move |font| {
            loveletter_font::shapes::turn_placement_op(font, &glyph, index, scale_by, rotate_by)
        });
    }

    /// Mark Region in Notes: the typed region becomes the canvas's marked
    /// region for the glyph in the editor, offered and chosen.
    pub fn notes_mark_region(&self) {
        let Some(view) = self.notes_view() else {
            return;
        };
        let Some(editor) = self
            .editor
            .borrow()
            .clone()
            .filter(|e| e.window.is_visible() && e.glyph_name().is_some())
        else {
            view.show_error(tr!("Open a glyph in the editor to mark a region on it."));
            return;
        };
        let Some((x, y, width, height)) = view.region() else {
            view.show_error(tr!(
                "A region needs four numbers: X, Y, width and height greater than 0."
            ));
            return;
        };
        view.show_error("");
        editor.set_marked_region(kurbo::Rect::new(x, y, x + width, y + height));
    }

    /// Every note as the dialog lists it, oldest first. A resolved note names
    /// the change that answered it, once the dialog has read that change's
    /// name from the history (off the main thread: see
    /// [`crate::notes::NotesView::read_summaries`]).
    fn note_rows(&self, view: &crate::notes::NotesView) -> Vec<crate::notes::NoteRow> {
        let guard = self.session.borrow();
        let Some(session) = guard.as_ref() else {
            return Vec::new();
        };
        let open_only = view.open_only();
        session
            .font()
            .notes
            .iter()
            .filter(|n| !open_only || n.status == NoteStatus::Open)
            .map(|n| {
                let target = note_target_label(&n.target);
                let resolved_by = n.resolved_by.filter(|_| n.status == NoteStatus::Resolved);
                let line = match resolved_by {
                    Some(by) => ids::note_resolved_line(
                        n.id,
                        by,
                        match &view.summary(by) {
                            Some(read) => read.as_deref(),
                            None => Some(ids::note_change_reading()),
                        },
                        &target,
                        &n.text,
                        &n.author,
                        n.resolution.as_deref(),
                    ),
                    None => ids::note_open_line(n.id, &target, &n.text, &n.author),
                };
                let glyph = match &n.target {
                    NoteTarget::TextRun { glyphs, .. } => glyphs.first().cloned(),
                    other => other.glyph().map(str::to_owned),
                };
                crate::notes::NoteRow {
                    id: n.id,
                    line,
                    glyph,
                    resolved_by,
                }
            })
            .collect()
    }

    /// The font changed, or a control moved: make the Notes dialog follow, and
    /// read the names of changes that a resolved note newly names.
    pub fn pairs_view(&self) -> Option<Rc<crate::kerning_pairs::PairsView>> {
        self.pairs.borrow().clone()
    }

    pub fn set_pairs_view(&self, view: Option<Rc<crate::kerning_pairs::PairsView>>) {
        *self.pairs.borrow_mut() = view;
    }

    /// Draw the Kerning Pairs list again from the font as it stands now.
    pub fn refresh_pairs_view(&self) {
        let Some(view) = self.pairs_view() else {
            return;
        };
        if let Some(session) = self.session.borrow().as_ref() {
            view.draw(session.font());
        }
    }

    pub fn history_view(&self) -> Option<Rc<crate::history::HistoryView>> {
        self.history.borrow().clone()
    }

    pub fn set_history_view(&self, view: Option<Rc<crate::history::HistoryView>>) {
        *self.history.borrow_mut() = view;
    }

    /// Read the latest changes again, as `history` lists them.
    pub fn refresh_history_view(&self) {
        let Some(view) = self.history_view() else {
            return;
        };
        let (since, until) = view.bounds();
        let cut = since.is_some() || until.is_some();
        let heads = self
            .session
            .borrow()
            .as_ref()
            .map(|session| session.history_between(since, until, crate::history::LISTED));
        match heads {
            Some(Ok((heads, in_range, cursor))) => view.set_rows(
                heads
                    .iter()
                    .rev()
                    .map(|h| crate::history::HistoryRow {
                        id: h.id,
                        line: ids::history_line(h.id, &h.summary, &h.actor, h.id <= cursor),
                        at: h.at,
                        applied: h.id <= cursor,
                    })
                    .collect(),
                cut,
                in_range,
            ),
            Some(Err(e)) => view.show_error(&plain_error(tr!("Could not read the history"), &e)),
            None => {}
        }
    }

    pub fn history_choose(&self, index: usize) {
        let Some(view) = self.history_view() else {
            return;
        };
        if view.choose(index).is_some() {
            view.show_error("");
            self.refresh_history_view();
        }
    }

    /// Undo Back to This Change: `undo --id` on every change in effect from
    /// the newest down to the chosen one.
    pub fn history_undo(&self) {
        let Some(view) = self.history_view() else {
            return;
        };
        let Some(row) = view.chosen() else {
            view.show_error(tr!("Choose a change in the list to undo it."));
            return;
        };
        if !row.applied {
            view.show_error(tr!(
                "This change is undone already. Edit > Redo brings it back."
            ));
            return;
        }
        let id = row.id;
        let back = view.back_to_chosen();
        self.edit(
            move |session| session.undo(&back),
            move |this, outcome| match outcome {
                Ok(undone) => {
                    view.show_error("");
                    let summary = undone
                        .iter()
                        .find(|e| e.id == id)
                        .map(|e| e.summary.clone())
                        .unwrap_or_default();
                    this.set_last_change(&ids::undid_line(id, &summary));
                    this.refresh();
                }
                Err(e) => view.show_error(&plain_error(tr!("Could not undo"), &e)),
            },
        );
    }

    pub fn refresh_notes_view(&self) {
        let Some(view) = self.notes_view() else {
            return;
        };
        let wanted = self.session.borrow().as_ref().map(|session| {
            (
                session.store().root().to_owned(),
                loveletter_font::notes::resolving_changes(session.font()),
            )
        });
        if let Some((root, wanted)) = wanted {
            view.read_summaries(root, wanted);
        }
        view.set_targets(&self.note_targets());
        view.set_rows(self.note_rows(&view));
    }

    /// What the person marked is most likely what they mean: text that they
    /// selected, else a point or region on the canvas.
    pub fn choose_marked_note_target(&self) {
        let Some(view) = self.notes_view() else {
            return;
        };
        let targets = self.note_targets();
        let chosen = view
            .selection()
            .and_then(|s| {
                targets
                    .iter()
                    .find(|(_, t)| matches!(t, NoteTarget::TextRun { text, .. } if *text == s))
            })
            .or_else(|| {
                targets.iter().rfind(|(_, t)| {
                    matches!(t, NoteTarget::Region { .. } | NoteTarget::Handle { .. })
                })
            });
        if let Some((_, target)) = chosen {
            view.select_target(target);
        }
    }

    /// A region was marked on the canvas: offer it, chosen.
    pub fn editor_region_marked(&self) {
        if let (Some(view), Some(r)) = (self.notes_view(), self.editor_marked_region()) {
            view.show_region(r.x0, r.y0, r.width(), r.height());
        }
        self.refresh_notes_view();
        let region = self
            .note_targets()
            .into_iter()
            .map(|(_, t)| t)
            .find(|t| matches!(t, NoteTarget::Region { .. }));
        if let (Some(view), Some(region)) = (self.notes_view(), region) {
            view.select_target(&region);
        }
    }

    pub fn notes_add(&self) {
        let Some(view) = self.notes_view() else {
            return;
        };
        let Some(target) = view.chosen_target() else {
            view.show_error(tr!(
                "Open a glyph in the editor, or type in the preview, to say what the note is about."
            ));
            return;
        };
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let added = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::notes::add(session.font(), target, &view.text(), ACTOR, created)
        };
        let (op, id) = match added {
            Ok((op, note)) => (op, note.id),
            Err(e) => {
                view.show_error(&plain_error(tr!("Could not add the note"), &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    view.show_error("");
                    view.clear_text();
                    this.set_last_change(&ids::note_added_line(id));
                    this.refresh();
                }
                Err(e) => view.show_error(&plain_error(tr!("Could not add the note"), &e)),
            },
        );
    }

    /// A row was pressed: choose the note and open its glyph.
    pub fn notes_choose(self: &Rc<Self>, index: usize) {
        let Some(view) = self.notes_view() else {
            return;
        };
        let Some(row) = view.choose(index) else {
            return;
        };
        view.show_error("");
        self.refresh_notes_view();
        if let Some(glyph) = row.glyph {
            self.open_editor(&glyph);
        }
    }

    /// Reopen or delete the chosen note: one recorded op each.
    pub fn notes_change(
        &self,
        op_for: fn(&loveletter_font::Font, u64) -> loveletter_font::Result<Op>,
    ) {
        let Some(view) = self.notes_view() else {
            return;
        };
        let Some(row) = view.chosen() else {
            view.show_error(tr!("Choose a note first."));
            return;
        };
        let op = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            op_for(session.font(), row.id)
        };
        let op = match op {
            Ok(op) => op,
            Err(e) => {
                view.show_error(&plain_error(tr!("Could not change the note"), &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    view.show_error("");
                    this.refresh();
                }
                Err(e) => view.show_error(&plain_error(tr!("Could not change the note"), &e)),
            },
        );
    }

    /// Undo That Change: undo exactly the entry that resolved the chosen note,
    /// by its id, as `loveletter undo --id` does. Refused when it is no longer
    /// the latest change.
    /// Resolve: `note resolve --by` the newest change in effect that is not
    /// a note's own, made since the chosen note was written.
    pub fn notes_resolve(&self) {
        let Some(view) = self.notes_view() else {
            return;
        };
        let Some(id) = view
            .chosen()
            .filter(|r| r.resolved_by.is_none())
            .map(|r| r.id)
        else {
            view.show_error(tr!("Choose an open note to resolve it."));
            return;
        };
        let by = match self.session.borrow().as_ref() {
            Some(session) => loveletter_font::notes::answering_change_in(session, id),
            None => return,
        };
        let by = match by {
            Ok(Some(by)) => by,
            Ok(None) => {
                view.show_error(tr!(
                    "Nothing changed since this note was written: make the change first, then resolve the note."
                ));
                return;
            }
            Err(e) => {
                view.show_error(&plain_error(tr!("Could not resolve the note"), &e));
                return;
            }
        };
        self.edit(
            move |session| {
                let op = loveletter_font::notes::resolve(session.font(), id, by, None)?;
                session.execute(op)
            },
            move |this, outcome| match outcome {
                Ok(_) => {
                    view.show_error("");
                    this.set_last_change(&ids::note_resolved_by_line(id, by));
                    this.refresh();
                }
                Err(e) => view.show_error(&plain_error(tr!("Could not resolve the note"), &e)),
            },
        );
    }

    pub fn notes_undo_change(&self) {
        let Some(view) = self.notes_view() else {
            return;
        };
        let Some((id, by)) = view
            .chosen()
            .and_then(|r| r.resolved_by.map(|by| (r.id, by)))
        else {
            view.show_error(tr!(
                "Choose a resolved note to undo the change that answered it."
            ));
            return;
        };
        self.edit(
            move |session| {
                // The note's own resolution sits on top of the change. Both are
                // undone, and the note opens again.
                let ids = loveletter_font::notes::undo_answer_in(session, id, by)?;
                session.undo(&ids)
            },
            move |this, outcome| match outcome {
                Ok(undone) => {
                    view.show_error("");
                    let summary = undone
                        .iter()
                        .find(|e| e.id == by)
                        .map(|e| e.summary.clone())
                        .unwrap_or_default();
                    this.set_last_change(&ids::undid_line(by, &summary));
                    this.refresh();
                }
                Err(e) => view.show_error(&plain_error(tr!("Could not undo"), &e)),
            },
        );
    }

    pub fn editor_status(&self, text: &str) {
        if let Some(editor) = self.editor.borrow().as_ref() {
            editor.set_status(text);
        }
    }

    /// Previous or Next: open the glyph `delta` places along the grid's order
    /// (wrapping at the ends), and put its name in the main window's field, so
    /// that the two never disagree.
    pub fn editor_step_glyph(self: &Rc<Self>, delta: isize) {
        let current = self.editor.borrow().as_ref().and_then(|e| e.glyph_name());
        let next = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let names: Vec<String> = ids::grid_glyphs(session.font())
                .into_iter()
                .map(|g| g.name.clone())
                .collect();
            if names.is_empty() {
                return;
            }
            let at = current
                .as_deref()
                .and_then(|name| names.iter().position(|n| n == name))
                .map_or(0, |i| i as isize + delta);
            let len = names.len() as isize;
            names[at.rem_euclid(len) as usize].clone()
        };
        self.editor_field.set_text(&next);
        self.open_editor(&next);
    }

    /// Run a glyph-level op and refresh. The dialog reports the error itself.
    /// An edit queued while another process holds the font returns `Ok` at
    /// once, and a refusal of it goes to the status line (see
    /// [`Self::edit_told`]).
    pub fn glyph_execute(&self, op: Op) -> loveletter_font::Result<()> {
        self.edit_told(
            move |session| session.execute(op),
            |this, outcome| {
                outcome.map(|_| {
                    this.refresh();
                    this.show_rekern();
                })
            },
            |this, e| this.set_status(&plain_error(tr!("Could not change the glyph"), &e)),
        )
    }

    /// What Clear does to a pair, as `kern delete` does. A hand pair loses its
    /// value. A pair that the measure kerned is kept at 0 by hand, which
    /// counts as a vote when the voice is fitted.
    pub fn clear_pair_op(&self, left: &str, right: &str) -> Op {
        match self.session.borrow().as_ref() {
            Some(session) => loveletter_font::clear_pair_op(session.font(), left, right).0,
            None => Op::SetKern {
                left: left.to_owned(),
                right: right.to_owned(),
                value: None,
                by_hand: false,
            },
        }
    }

    /// Run one op from a dialog and refresh. A refusal comes back as a
    /// plain-language sentence for the dialog to show. `Ok` once the edit is
    /// made. When another process holds the font, `Ok` once the edit is
    /// queued. It is then written as soon as the font is free. Meanwhile the
    /// status line reports that the font is held, and a refusal is reported
    /// there (see [`Self::edit_told`]).
    pub fn op_execute(&self, op: Op, failed: &str) -> Result<(), String> {
        if self.session.borrow().is_none() {
            return Err(tr!("Open or create a font first.").into());
        }
        let failed = failed.to_owned();
        self.edit_told(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_rekern();
                    Ok(())
                }
                Err(e) => Err(plain_error(&failed, &e)),
            },
            |this, text| this.set_status(&text),
        )
    }

    /// Glyph › Transform…: the op that `glyph transform` runs. Once it is in,
    /// the last-change line says how the advance and the width of the ink
    /// moved, as the command's `transformed` reply does.
    pub fn transform_glyph(&self, op: Op) -> Result<(), String> {
        if self.session.borrow().is_none() {
            return Err(tr!("Open or create a font first.").into());
        }
        let name = match &op {
            Op::TransformGlyph { glyph, .. } => glyph.clone(),
            _ => String::new(),
        };
        let before = self
            .with_font(|font| font.glyph(&name).ok().cloned())
            .flatten();
        self.edit_told(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_rekern();
                    let moved = before.and_then(|before| {
                        this.with_font(|font| {
                            let after = font.glyph(&name).ok()?;
                            loveletter_font::glyph_transform::Transformed::between(&before, after)
                                .ok()
                                .flatten()
                        })
                        .flatten()
                    });
                    this.set_last_change(
                        &moved.map_or_else(String::new, |m| ids::transformed_line(&name, &m)),
                    );
                    Ok(())
                }
                Err(e) => Err(plain_error(tr!("Could not scale the glyph"), &e)),
            },
            |this, text| this.set_status(&text),
        )
    }

    /// Compose: what `font add-ligatures --compose <letter>` does, in one undo
    /// step. The status row reports how many were composed and what was
    /// skipped.
    pub fn compose_ligatures(&self, lead: &str) -> Result<(), String> {
        let composed = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Err(tr!("Open or create a font first.").into());
            };
            loveletter_font::compose::compose_ligatures(session.font(), lead)
        };
        let composition =
            composed.map_err(|e| plain_error(tr!("Could not compose the ligatures"), &e))?;
        let op = composition.op.clone();
        let lead = lead.to_owned();
        self.edit_told(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    let skipped: Vec<String> = composition
                        .skipped
                        .iter()
                        .map(|s| s.glyph.clone())
                        .collect();
                    this.set_status(&ids::composed_line(
                        composition.glyphs.len(),
                        &lead,
                        &skipped,
                    ));
                    Ok(())
                }
                Err(e) => Err(plain_error(tr!("Could not compose the ligatures"), &e)),
            },
            |this, text| this.set_status(&text),
        )
    }

    /// Compose from Structure: what `glyph compose <name> --ids <structure>
    /// --redraw` does, in one undo step. The status row reports what was
    /// composed, and what was squeezed because a form was missing.
    pub fn compose_structure(&self, glyph: &str, structure: &str) -> Result<(), String> {
        use loveletter_font::han_compose::{ComposeStatus, compose_glyph, missing_parts_error};
        let composed = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Err(tr!("Open or create a font first.").into());
            };
            compose_glyph(session.font(), glyph, structure, true).and_then(|c| {
                if c.composed.status == ComposeStatus::MissingParts {
                    return Err(missing_parts_error(&c.composed));
                }
                Ok(c)
            })
        };
        let c =
            composed.map_err(|e| plain_error(tr!("Could not compose from the structure"), &e))?;
        let (op, composed) = (c.op.clone(), c.composed);
        let glyph = glyph.to_owned();
        self.edit_told(
            move |session| match op {
                Some(op) => session.execute(op).map(|_| ()),
                None => Ok(()),
            },
            move |this, outcome| match outcome {
                Ok(()) => {
                    this.refresh();
                    if composed.status == ComposeStatus::Unchanged {
                        this.set_status(&ids::unchanged_structure_line(
                            &glyph,
                            &composed.structure,
                        ));
                    } else {
                        let squeezed: Vec<String> = composed
                            .parts
                            .iter()
                            .filter(|p| p.note.is_some())
                            .map(|p| p.ch.to_string())
                            .collect();
                        this.set_status(&ids::composed_structure_line(
                            &glyph,
                            &composed.structure,
                            &squeezed,
                        ));
                    }
                    Ok(())
                }
                Err(e) => Err(plain_error(tr!("Could not compose from the structure"), &e)),
            },
            |this, text| this.set_status(&text),
        )
    }

    /// How many glyphs each built-in template would add to the font, as
    /// `(name, script, count)`, for the Add Glyphs from Template dialog.
    pub fn template_counts(&self) -> Result<Vec<(String, String, usize)>, String> {
        let guard = self.session.borrow();
        let Some(session) = guard.as_ref() else {
            return Err(tr!("Open or create a font to add glyphs to it.").into());
        };
        loveletter_font::template::missing_counts(session.font())
            .map_err(|e| plain_error(tr!("Could not add the glyphs"), &e))
    }

    /// Add Glyphs from Template: what `font add-template <name>` does, in one
    /// undo step. The last-change line reports how many glyphs were added.
    pub fn add_template(&self, name: &str) -> Result<(), String> {
        let addition = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Err(tr!("Open or create a font first.").into());
            };
            loveletter_font::template::addition(session.font(), name)
        };
        let addition = addition.map_err(|e| plain_error(tr!("Could not add the glyphs"), &e))?;
        let skipped: Vec<char> = addition.skipped.iter().map(|s| s.character).collect();
        let (op, added, script) = (addition.op, addition.added, addition.script);
        self.edit_told(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.set_last_change(&ids::add_template_line(added.len(), &script, &skipped));
                    this.show_rekern();
                    if let Some(first) = added.first() {
                        this.reveal_group_in_grid(first);
                    }
                    Ok(())
                }
                Err(e) => Err(plain_error(tr!("Could not add the glyphs"), &e)),
            },
            |this, text| this.set_status(&text),
        )
    }

    /// Copy: what `glyph copy <name> --from <font> --as <name>` does, in one
    /// undo step.
    pub fn copy_glyph(
        &self,
        from: &std::path::Path,
        name: &str,
        as_name: Option<&str>,
    ) -> Result<(), String> {
        let label = from.display().to_string();
        let copied = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Err(tr!("Open or create a font first.").into());
            };
            loveletter_format::open_font_to_borrow_from(from).and_then(|source| {
                loveletter_font::glyph_copy::copy_glyph(
                    session.font(),
                    &source,
                    &label,
                    name,
                    as_name,
                )
            })
        };
        let copied = copied.map_err(|e| plain_error(tr!("Could not copy the glyph"), &e))?;
        let op = copied.op.clone();
        self.edit_told(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.set_status(&ids::copied_with_parts_line(
                        &copied.glyph,
                        &label,
                        &copied.brought_along,
                    ));
                    Ok(())
                }
                Err(e) => Err(plain_error(tr!("Could not copy the glyph"), &e)),
            },
            |this, text| this.set_status(&text),
        )
    }

    /// The text in the main window's glyph field, to propose in a dialog.
    pub fn editor_field_text(&self) -> String {
        self.editor_field.text().to_string()
    }

    /// The font's current metrics, so an empty field keeps its value.
    pub fn current_metrics(&self) -> Metrics {
        self.session
            .borrow()
            .as_ref()
            .map(|s| s.font().metrics.clone())
            .unwrap_or_default()
    }

    /// What the font says about itself, to fill the Names and Licence
    /// dialog; `None` when no font is open.
    pub fn current_info(&self) -> Option<loveletter_font::FontInfo> {
        self.session
            .borrow()
            .as_ref()
            .map(|s| s.font().info.clone())
    }

    /// A glyph's aperture as `glyph measure` measures it, to fill the Aperture
    /// dialog; `None` when it has no mouth.
    pub fn glyph_aperture(&self, name: &str) -> Option<f64> {
        let guard = self.session.borrow();
        let font = guard.as_ref()?.font();
        loveletter_font::measure_glyph(font, font.glyph(name).ok()?)
            .ok()?
            .aperture
    }

    /// What `glyph aperture` does: every named glyph, in one undo step. The
    /// last-change line reports where each mouth went.
    pub fn aperture_execute(&self, glyphs: &[String], by: f64, failed: &str) -> Result<(), String> {
        let worked = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Err(tr!("Open or create a font first.").into());
            };
            loveletter_font::aperture_op(session.font(), glyphs, by)
        };
        let (op, changes, skipped) = worked.map_err(|e| plain_error(failed, &e))?;
        let failed = failed.to_owned();
        self.edit_told(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    let changes: Vec<(&str, f64, f64, f64)> = changes
                        .iter()
                        .map(|c| (c.glyph.as_str(), c.before, c.after, c.asked))
                        .collect();
                    let skipped: Vec<&str> = skipped.iter().map(|s| s.glyph.as_str()).collect();
                    this.refresh();
                    this.set_last_change(&ids::aperture_line(&changes, &skipped));
                    Ok(())
                }
                Err(e) => Err(plain_error(&failed, &e)),
            },
            |this, text| this.set_status(&text),
        )
    }

    /// A glyph's advance, to fill the Advance dialog.
    pub fn glyph_advance(&self, name: &str) -> f64 {
        self.session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().glyph(name).ok())
            .map(|g| g.advance)
            .unwrap_or(500.0)
    }

    /// A glyph's code points as `U+0061, U+0062`, to fill the Unicode dialog.
    pub fn glyph_unicodes_text(&self, name: &str) -> String {
        self.session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().glyph(name).ok())
            .map(|g| {
                g.unicodes
                    .iter()
                    .map(|c| format!("U+{:04X}", *c as u32))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    }

    /// A glyph's anchors as JSON, to fill the Anchors dialog.
    pub fn glyph_anchors_json(&self, name: &str) -> String {
        self.session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().glyph(name).ok())
            .and_then(|g| {
                serde_json::to_string(&loveletter_font::mark_seating::anchors_to_edit(g)).ok()
            })
            .unwrap_or_else(|| "[]".to_owned())
    }

    /// A glyph's joining form, to fill the Shaping dialog.
    pub fn glyph_shaping(&self, name: &str) -> Option<loveletter_font::Shaping> {
        self.session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().glyph(name).ok())
            .and_then(|g| g.shaping)
    }

    /// A glyph's reordering form, to fill the Reordering dialog.
    pub fn glyph_reordering(&self, name: &str) -> Option<loveletter_font::Reordering> {
        self.session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().glyph(name).ok())
            .and_then(|g| g.reordering.clone())
    }

    /// The glyph named in the main window's field, empty when none is.
    pub fn glyph_in_view(&self) -> String {
        self.editor_field.text().trim().to_owned()
    }

    /// The glyph named in the main window's field, or nothing (with a hint).
    pub fn field_glyph_name(&self) -> Option<String> {
        let name = self.editor_field.text().to_string();
        let name = name.trim().to_owned();
        if name.is_empty() {
            self.set_status(tr!(
                "Type a glyph name first, or click a glyph in the grid."
            ));
            return None;
        }
        Some(name)
    }

    /// Glyph > New Glyph…: a dialog for the glyph's name, code point and advance.
    pub fn new_glyph(self: &Rc<Self>) {
        crate::new_glyph::show(self.clone());
    }

    /// Glyph > Delete Glyph: remove the field's glyph; undo restores it
    /// whole. When other glyphs are built on it, ask first, where `glyph
    /// delete` would refuse. The choices: keep them drawn as they stand,
    /// delete them too, or cancel.
    pub fn delete_field_glyph(self: &Rc<Self>) {
        use loveletter_font::dependents::{OnDependents, built_on};
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let dependents = match self.session.borrow().as_ref() {
            Some(session) => built_on(session.font(), &name),
            None => return,
        };
        if dependents.is_empty() {
            self.delete_glyph(&name, OnDependents::Refuse);
            return;
        }
        let shell = self.clone();
        crate::alert::show(
            &self.window,
            &crate::alert::Alert {
                id: ids::DELETE_GLYPH_ALERT,
                title: &trf!("Other glyphs are built on {}", name),
                detail: &trf!(
                    "{}. Keep them, each drawn as it stands, or delete them too? Either way {} goes, in one change that Undo takes back.",
                    loveletter_ui_text::built_on(&dependents),
                    name
                ),
                answers: &[
                    crate::alert::Answer {
                        id: "cancel",
                        caption: tr!("Cancel"),
                        name: ids::DELETE_GLYPH_CANCEL,
                    },
                    crate::alert::Answer {
                        id: "delete",
                        caption: tr!("Delete Them Too"),
                        name: ids::DELETE_GLYPH_WITH_DEPENDENTS,
                    },
                    crate::alert::Answer {
                        id: "detach",
                        caption: tr!("Keep Them as Drawn"),
                        name: ids::DELETE_GLYPH_DETACH,
                    },
                ],
                // Return keeps them: deleting them too is never the default
                // (GNOME HIG).
                default: "detach",
                close: "cancel",
                destructive: Some("delete"),
            },
            move |answer| match answer {
                "detach" => shell.delete_glyph(&name, OnDependents::Detach),
                "delete" => shell.delete_glyph(&name, OnDependents::Delete),
                _ => {}
            },
        );
    }

    /// Delete `name` as `glyph delete` does with `on_dependents`.
    fn delete_glyph(&self, name: &str, on_dependents: loveletter_font::dependents::OnDependents) {
        let op = match self.session.borrow().as_ref() {
            Some(session) => {
                loveletter_font::dependents::delete_op(session.font(), name, on_dependents)
            }
            None => return,
        };
        if let Err(e) = op.and_then(|deletion| self.glyph_execute(deletion.op)) {
            self.set_status(&plain_error(tr!("Could not delete the glyph"), &e));
        }
    }

    /// Glyph > Derive All Glyphs: accept every placeholder that has strokes,
    /// as one change: what `glyph derive --all` does.
    pub fn derive_all_glyphs(&self) {
        let op = match self.session.borrow().as_ref() {
            Some(session) => loveletter_font::derive_all_op(session.font()),
            None => return,
        };
        if let Err(e) = op.and_then(|op| self.glyph_execute(op)) {
            self.set_status(&plain_error(tr!("Could not derive the glyphs"), &e));
        }
    }

    /// Glyph > Redraw Ligature: draw the field's ligature again from its
    /// letters as they are now, the way it was drawn, as `glyph
    /// redraw-ligature` does. This is one undo step, after which the ligature
    /// follows its letters. A ligature already drawn that way does not change,
    /// and the app reports that.
    pub fn redraw_field_ligature(&self) {
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let redraw = match self.session.borrow().as_ref() {
            Some(session) => loveletter_font::compose::redraw_op(session.font(), &name),
            None => return,
        };
        let redraw = match redraw {
            Ok(redraw) => redraw,
            Err(e) => {
                self.set_status(&plain_error(tr!("Could not redraw the ligature"), &e));
                return;
            }
        };
        let Some(op) = redraw.op.clone() else {
            self.set_status(&ids::redraw_ligature_line(&redraw));
            return;
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_rekern();
                    this.set_status(&ids::redraw_ligature_line(&redraw));
                }
                Err(e) => {
                    this.set_status(&plain_error(tr!("Could not redraw the ligature"), &e));
                }
            },
        );
    }

    /// Glyph > Absorb Outline Overrides: take the corrections that the pen
    /// can draw into the field's glyph, as `glyph override absorb` does, in
    /// one undo step.
    pub fn absorb_field_corrections(&self) {
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let line = trf!("Took the corrections of {} into its skeleton.", name);
        self.edit(
            {
                let name = name.clone();
                move |session| {
                    session.execute_built(|font| {
                        loveletter_font::skeleton_fit::absorb_op(font, &name, 1.0).map(|(op, _)| op)
                    })
                }
            },
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_rekern();
                    this.set_status(&line);
                }
                Err(e) => this.set_status(&plain_error(
                    tr!("Could not take the corrections into the skeleton"),
                    &e,
                )),
            },
        );
    }

    /// Glyph > Fit Skeleton to Outline: find the skeleton that draws the
    /// field's baked outline, as `glyph fit-skeleton` does, in one undo step.
    pub fn fit_field_skeleton(&self) {
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let line = trf!("Fitted a skeleton to the outline of {}.", name);
        self.edit(
            {
                let name = name.clone();
                move |session| {
                    session.execute_built(|font| {
                        loveletter_font::skeleton_fit::fit_skeleton_op(font, &name, 1.0)
                            .map(|(op, _)| op)
                    })
                }
            },
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_rekern();
                    this.set_status(&line);
                }
                Err(e) => this.set_status(&plain_error(
                    tr!("Could not fit a skeleton to the outline"),
                    &e,
                )),
            },
        );
    }

    /// Offer Redraw Ligature while the glyph field names a ligature of
    /// letters (not a coding ligature), the only kind of glyph that it can
    /// act on.
    fn offer_redraw_ligature(&self) {
        let name = self.editor_field.text().trim().to_owned();
        let offered = self
            .with_font(|font| {
                font.glyphs.get(&name).is_some_and(|g| {
                    g.ligature_of.len() >= 2 && !loveletter_font::code_ligatures::is_code_glyph(g)
                })
            })
            .unwrap_or(false);
        self.redraw_ligature.set_sensitive(offered);
        // Absorb needs corrections; Fit needs a baked outline.
        let absorbable = self
            .with_font(|font| {
                font.glyphs
                    .get(&name)
                    .is_some_and(|g| !g.overrides.is_empty())
            })
            .unwrap_or(false);
        self.absorb_overrides.set_sensitive(absorbable);
        let baked = self
            .with_font(|font| font.glyphs.get(&name).is_some_and(|g| g.baked))
            .unwrap_or(false);
        self.fit_skeleton.set_sensitive(baked);
        let left_form = self
            .with_font(|font| loveletter_font::reduced_forms::offers_left_form(font, &name))
            .unwrap_or(false);
        self.left_form.set_sensitive(left_form);
        let wide_form = self
            .with_font(|font| loveletter_font::reduced_forms::offers_wide_form(font, &name))
            .unwrap_or(false);
        self.wide_form.set_sensitive(wide_form);
        // Add Flourish needs a glyph that takes a flourish that it does not
        // have yet; Remove Flourish needs one that carries a flourish.
        let takes_flourish = self
            .with_font(|font| loveletter_font::flourish::offered_kind(font, &name).is_some())
            .unwrap_or(false);
        self.add_flourish.set_sensitive(takes_flourish);
        let has_flourish = self
            .with_font(|font| loveletter_font::flourish::has_flourish(font, &name))
            .unwrap_or(false);
        self.remove_flourish.set_sensitive(has_flourish);
    }

    /// Glyph > Add Flourish and Remove Flourish: give the field's glyph the
    /// flourish that fits it, or take its flourish off, as `glyph flourish`
    /// does. One undo step.
    pub fn flourish_field_glyph(&self, remove: bool) {
        let failed = if remove {
            tr!("Could not remove the flourish")
        } else {
            tr!("Could not add the flourish")
        };
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let request = loveletter_font::flourish::Request {
            remove,
            ..loveletter_font::flourish::Request::one(&name)
        };
        let done = match self.session.borrow().as_ref() {
            Some(session) => loveletter_font::flourish::flourish(session.font(), &request),
            None => return,
        };
        let done = match done {
            Ok(done) => done,
            Err(e) => return self.set_status(&plain_error(failed, &e)),
        };
        let Some(op) = done.op.clone() else {
            return self.set_status(&ids::flourish_line(&done));
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.offer_redraw_ligature();
                    this.set_status(&ids::flourish_line(&done));
                }
                Err(e) => this.set_status(&plain_error(failed, &e)),
            },
        );
    }

    /// Glyph > Draw Left Form: give the field's Han part a left form drawn
    /// from its strokes, and compose again the characters that have it on
    /// their left, as `glyph draw-left-form` does. One undo step.
    pub fn draw_field_left_form(&self) {
        self.draw_field_form(
            loveletter_font::reduced_forms::draw_left_forms,
            ids::left_form_line,
            tr!("Could not draw the left form"),
        );
    }

    /// Glyph > Draw Wide Form: give the field's Han part a wide form drawn
    /// from its strokes, and compose again the characters that have it in a
    /// stack, as `glyph draw-wide-form` does. One undo step.
    pub fn draw_field_wide_form(&self) {
        self.draw_field_form(
            loveletter_font::reduced_forms::draw_wide_forms,
            ids::wide_form_line,
            tr!("Could not draw the wide form"),
        );
    }

    /// Draw a form of the field's Han part with `draw`, and say what was
    /// drawn with `line`.
    fn draw_field_form(
        &self,
        draw: fn(
            &loveletter_font::Font,
            &[String],
        ) -> loveletter_font::Result<loveletter_font::reduced_forms::DrawnForms>,
        line: fn(&loveletter_font::reduced_forms::DrawnForms) -> String,
        failed: &'static str,
    ) {
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let drawn = match self.session.borrow().as_ref() {
            Some(session) => draw(session.font(), &[name]),
            None => return,
        };
        let drawn = match drawn {
            Ok(drawn) => drawn,
            Err(e) => return self.set_status(&plain_error(failed, &e)),
        };
        let Some(op) = drawn.op.clone() else {
            return;
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.offer_redraw_ligature();
                    this.set_status(&line(&drawn));
                }
                Err(e) => this.set_status(&plain_error(failed, &e)),
            },
        );
    }

    /// Glyph > Derive Glyph: accept the field's placeholder into the font.
    pub fn derive_field_glyph(&self) {
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        if let Err(e) = self.glyph_execute(Op::DeriveGlyph { glyph: name }) {
            self.set_status(&plain_error(tr!("Could not derive the glyph"), &e));
        }
    }

    pub fn editor_apply_pen(&self) {
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.glyph_name() else {
            return;
        };
        match editor.pen() {
            Ok(pen) => self.editor_execute(Op::SetGlyphPen {
                glyph: name,
                pen: Some(pen),
            }),
            Err(e) => editor.set_status(&plain_error(tr!("Could not apply the pen"), &e)),
        }
    }

    /// Set in the pen panel: the share of the style's pen that the glyph is
    /// drawn with, as `glyph set-pen-scale` sets it. An empty field draws it
    /// with the whole pen again.
    pub fn editor_pen_share(&self) {
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.glyph_name() else {
            return;
        };
        let text = editor.pen_share_text();
        let text = text.trim().trim_end_matches('%').trim();
        let scale = if text.is_empty() {
            None
        } else {
            match text.replace(',', ".").parse::<f64>() {
                Ok(percent) if percent > 0.0 => Some(percent / 100.0),
                _ => {
                    editor.set_status(tr!(
                        "Write the pen share as a number of percent, such as 90."
                    ));
                    return;
                }
            }
        };
        self.editor_execute(Op::SetPenScale {
            glyph: name,
            scale,
            at_most: false,
        });
    }

    pub fn editor_follow_style(&self) {
        if self.editor_filling.get() {
            return;
        }
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.glyph_name() else {
            return;
        };
        let pen = if editor.follows_style() {
            None
        } else {
            self.session.borrow().as_ref().and_then(|s| {
                let font = s.font();
                font.glyph(&name).ok().map(|g| font.following_pen(g))
            })
        };
        self.editor_execute(Op::SetGlyphPen { glyph: name, pen });
    }

    /// "Cyrillic uses this pen". When on, the glyph's script takes the panel's
    /// pen, and the glyph follows it (`font set-script-style`, one undo step).
    /// When off, the script follows the font style again (`font
    /// clear-script-style`).
    pub fn editor_script_style(&self) {
        if self.editor_filling.get() {
            return;
        }
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.glyph_name() else {
            return;
        };
        let pen = if editor.script_style_on() {
            match editor.pen() {
                Ok(pen) => Some(pen),
                Err(e) => {
                    editor.set_status(&plain_error(tr!("Could not apply the pen"), &e));
                    self.refresh();
                    return;
                }
            }
        } else {
            None
        };
        let op = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::script_style_op(session.font(), &name, pen)
        };
        match op {
            Ok(op) => self.editor_execute(op),
            Err(e) => editor.set_status(&plain_error(tr!("Could not change the glyph"), &e)),
        }
    }

    pub fn editor_bake(&self) {
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.glyph_name() else {
            return;
        };
        let baked = self
            .session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().glyph(&name).ok().map(|g| g.baked))
            .unwrap_or(false);
        self.editor_execute(if baked {
            Op::Unbake { glyph: name }
        } else {
            Op::Bake { glyph: name }
        });
    }

    /// Extract Strokes: recover strokes from the baked outline, and draw the
    /// glyph from them again, with the outline kept underneath as the
    /// reference. This is `glyph extract-strokes --keep-reference` from the
    /// CLI, in one undo step. The status reports how faithfully the pen
    /// derives the original again, so that the eye and the number agree.
    pub fn editor_extract_strokes(&self) {
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.glyph_name() else {
            return;
        };
        let extracted = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            session
                .font()
                .glyph(&name)
                .map(|g| g.outline.clone())
                .and_then(|before| {
                    let (op, _reference) = loveletter_font::extract_strokes_keeping_reference(
                        session.font(),
                        session.store().root(),
                        &name,
                    )?;
                    Ok((op, before))
                })
        };
        let (op, before) = match extracted {
            Ok(extracted) => extracted,
            Err(e) => {
                editor.set_status(&plain_error(tr!("Could not extract strokes"), &e));
                return;
            }
        };
        self.edit(
            move |session| {
                session.execute(op)?;
                let after = session.font().glyph(&name)?;
                let mismatch = loveletter_font::mismatch(&before, &after.outline)?;
                Ok((after.strokes.len(), (1.0 - mismatch).max(0.0)))
            },
            move |this, outcome| match outcome {
                Ok((found, fidelity)) => {
                    this.refresh();
                    editor.set_status(&ids::fidelity_line(found, fidelity));
                }
                Err(e) => editor.set_status(&plain_error(tr!("Could not extract strokes"), &e)),
            },
        );
    }

    /// Add Stroke: add a stem at the glyph's centre with an id that no other
    /// stroke has, then select its first handle. This is `glyph add-stroke`
    /// from the CLI.
    pub fn editor_add_stroke(&self) {
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.glyph_name() else {
            return;
        };
        let (mut strokes, x_height, advance, baked) = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let font = session.font();
            let Ok(glyph) = font.glyph(&name) else {
                return;
            };
            (
                glyph.strokes.clone(),
                font.metrics.x_height,
                glyph.advance,
                glyph.baked,
            )
        };
        if baked {
            editor.set_status(tr!("The outline is baked; unbake it to add a stroke."));
            return;
        }
        let mut n = strokes.len() + 1;
        while strokes.iter().any(|s| s.id == format!("stroke-{n}")) {
            n += 1;
        }
        let id = format!("stroke-{n}");
        let x = advance / 2.0;
        strokes.push(loveletter_font::Stroke {
            flourish: None,
            id: id.clone(),
            role: loveletter_font::StrokeRole::Stem,
            skeleton: loveletter_font::SvgPath::new(format!("M {x} {x_height} L {x} 0")),
            start: None,
            end: None,
            width: loveletter_font::WidthProfile::Uniform,
        });
        self.editor_execute(Op::SetStrokes {
            glyph: name,
            strokes,
        });
        if let Some(editor) = self.editor.borrow().clone() {
            editor.select_stroke(&id);
            editor.set_status(tr!("A new stem at the centre: drag it, or use the arrows."));
        }
    }

    /// Delete Stroke: remove the selected handle's stroke, and derive the
    /// outline again without it. This is `glyph delete-stroke` from the CLI.
    /// The Joins menu: set whether the letter joins the next one, as `glyph
    /// join` does (the joins drawn again with it, one undo step).
    pub fn editor_join_choice(&self, index: u32) {
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.glyph_name() else {
            return;
        };
        let Some(choice) = ids::JOIN_CHOICES.get(index as usize).copied() else {
            return;
        };
        let op = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::cursive::set_join(session.font(), &name, choice)
        };
        match op {
            Ok(op) => self.editor_execute(op),
            Err(e) => self.editor_status(&plain_error(tr!("Could not set the join"), &e)),
        }
    }

    /// The Apex menu: draw the glyph's apexes its own way, or by its style's
    /// rule, as `glyph set-apex` does (one undo step).
    pub fn editor_apex_choice(&self, index: u32) {
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.glyph_name() else {
            return;
        };
        let Some(apex) = ids::APEX_CHOICES.get(index as usize).copied() else {
            return;
        };
        let unchanged = {
            let guard = self.session.borrow();
            guard
                .as_ref()
                .and_then(|s| s.font().glyphs.get(&name).map(|g| g.apex == apex))
                .unwrap_or(true)
        };
        if unchanged {
            return;
        }
        self.editor_execute(Op::SetGlyphApex { glyph: name, apex });
    }

    /// The Stroke menu: give the selected handle's stroke the chosen role
    /// or Han kind, as `glyph set-role` does (one `SetStrokes`, one undo
    /// step).
    pub fn editor_role_choice(&self, index: u32) {
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let (Some(name), Some(stroke)) = (editor.glyph_name(), editor.selected_stroke()) else {
            return;
        };
        let Some(role) = loveletter_font::StrokeRole::ALL
            .get(index as usize)
            .copied()
        else {
            return;
        };
        let op = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let Ok(glyph) = session.font().glyph(&name) else {
                return;
            };
            loveletter_font::stroke_role::set_role_op(glyph, &stroke, role)
        };
        match op {
            Ok(op) => self.editor_execute(op),
            Err(e) => self.editor_status(&plain_error(tr!("Could not set the stroke kind"), &e)),
        }
    }

    /// The End menu: set the selected stroke end to the chosen kind, as
    /// `glyph set-end` does (one `SetStrokes`, one undo step).
    pub fn editor_end_choice(&self, index: u32) {
        use loveletter_font::stroke_end::{EndChoice, end_of_handle, set_end_op};
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let (Some(name), Some(handle)) = (editor.glyph_name(), editor.selected_handle()) else {
            return;
        };
        let Some(choice) = EndChoice::ALL.get(index as usize).copied() else {
            return;
        };
        let op = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let Ok(glyph) = session.font().glyph(&name) else {
                return;
            };
            let Ok(Some((i, at_start))) = end_of_handle(glyph, &handle) else {
                return;
            };
            set_end_op(glyph, &glyph.strokes[i].id, at_start, choice.terminal())
        };
        match op {
            Ok(op) => self.editor_execute(op),
            Err(e) => self.editor_status(&plain_error(tr!("Could not set the end"), &e)),
        }
    }

    pub fn editor_delete_stroke(&self) {
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.glyph_name() else {
            return;
        };
        let Some(stroke) = editor.selected_stroke() else {
            editor.set_status(tr!("Press a point on the stroke to delete first."));
            return;
        };
        let strokes = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let Ok(glyph) = session.font().glyph(&name) else {
                return;
            };
            glyph
                .strokes
                .iter()
                .filter(|s| s.id != stroke)
                .cloned()
                .collect::<Vec<_>>()
        };
        editor.select(None);
        self.editor_execute(Op::SetStrokes {
            glyph: name,
            strokes,
        });
    }

    /// Set Ligature: the typed comma list becomes what the glyph stands in
    /// for; an empty list makes it an ordinary glyph again.
    pub fn editor_set_ligature(&self) {
        let Some(editor) = self.editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.glyph_name() else {
            return;
        };
        let components: Vec<String> = editor
            .ligature_field
            .text()
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        let whole_word = editor.ligature_whole_word_on();
        let kind = {
            let guard = self.session.borrow();
            guard
                .as_ref()
                .and_then(|s| s.font().glyph(&name).ok())
                .map_or(loveletter_font::LigatureKind::Liga, |g| g.ligature_kind)
                .with_whole_word(whole_word)
        };
        self.editor_execute(Op::SetLigature {
            glyph: name,
            components,
            kind,
        });
    }

    /// Undo or Redo: step over exactly the change that the item names, in the
    /// same history that `loveletter undo --id` and `redo --id` walk. When
    /// another actor changed the font since the item was named, nothing is
    /// undone. The status line reports that, and the item is renamed to the
    /// change that is on top now.
    pub fn step_history(&self, undo: bool) {
        let target = if undo {
            self.undo_target.get()
        } else {
            self.redo_target.get()
        };
        let Some(id) = target else {
            return;
        };
        self.edit(
            move |session| {
                if undo {
                    session.undo(&[id])
                } else {
                    session.redo(&[id])
                }
            },
            move |this, outcome| match outcome {
                Ok(stepped) => {
                    // A family-wide change was stepped in the other styles too.
                    // The line names them, as `undo` replies with `styles`.
                    let carry = this
                        .session
                        .borrow_mut()
                        .as_mut()
                        .map(|s| s.take_carry())
                        .unwrap_or_default();
                    this.add_to_last_change(&stepped_line(undo, &carry));
                    this.refresh();
                    // The change in view: the first glyph it changed, in
                    // grid order.
                    let changed: Vec<String> = stepped.into_iter().flat_map(|e| e.glyphs).collect();
                    let first = this.session.borrow().as_ref().and_then(|session| {
                        ids::grid_glyphs(session.font())
                            .into_iter()
                            .find(|g| changed.contains(&g.name))
                            .map(|g| g.name.clone())
                    });
                    if let Some(name) = first {
                        this.reveal_in_grid(&name);
                    }
                }
                Err(e) => {
                    this.set_status(&plain_error(
                        if undo {
                            tr!("Could not undo")
                        } else {
                            tr!("Could not redo")
                        },
                        &e,
                    ));
                    this.update_history_items();
                }
            },
        );
    }

    /// Make Undo and Redo name the change that they would step over, and
    /// enable them only when there is one.
    fn update_history_items(&self) {
        let ((undo, redo), style) = {
            let guard = self.session.borrow();
            let pair = guard
                .as_ref()
                .and_then(|s| s.next_undo_redo().ok())
                .unwrap_or((None, None));
            // In a family, each style keeps its own history, so name the style.
            let style = guard
                .as_ref()
                .filter(|s| s.styles().len() > 1)
                .map(|s| s.style());
            (pair, style)
        };
        let targets = (undo.as_ref().map(|e| e.id), redo.as_ref().map(|e| e.id));
        if targets != (self.undo_target.get(), self.redo_target.get()) {
            forget_typing();
        }
        self.undo_target.set(targets.0);
        self.redo_target.set(targets.1);
        let undo_summary = undo.as_ref().map(|e| e.summary.as_str());
        let redo_summary = redo.as_ref().map(|e| e.summary.as_str());
        let (undo_caption, redo_caption) = match &style {
            Some(style) => (
                ids::undo_caption_in(undo_summary, style),
                ids::redo_caption_in(redo_summary, style),
            ),
            None => (
                ids::undo_caption(undo_summary),
                ids::redo_caption(redo_summary),
            ),
        };
        // The caption names the change, and a screen reader announces it. GTK
        // names a button by its label, ahead of any accessible label set on
        // it. The description keeps the item's id, by which the driver finds
        // the item, so it is left alone here.
        self.undo.set_label(&undo_caption);
        self.redo.set_label(&redo_caption);
        self.undo.set_sensitive(undo.is_some());
        self.redo.set_sensitive(redo.is_some());
    }

    /// Every half second: detect what other processes did to the font.
    pub fn tick(&self) {
        self.preview_place.keep_dragged_width();
        self.poll_joining();
        self.poll_even();
        self.poll_balance();
        self.poll_compose_stale();
        self.poll_auto_kern();
        self.poll_auto_kern_vertical();
        self.poll_compose_han();
        self.poll_pen_write();
        self.poll_later_edits();
        self.show_pending_carry();
        self.poll_score();
        self.poll_check();
        self.poll_fix();
        self.poll_release();
        self.poll_compare_chars();
        self.poll_reading();
        self.poll_compare_text();
        self.poll_proof();
        self.reload_now();
    }

    /// Before a key or a click on `window` is handled, take in what another
    /// process (an agent, the CLI) wrote since the last tick. An edit is then
    /// built from the font as it is on disk, never from a copy half a second
    /// old, which would write an agent's undone change back.
    pub fn catch_up_before_input(self: &Rc<Self>, window: &impl IsA<gtk::Widget>) {
        let input = gtk::EventControllerLegacy::new();
        input.set_propagation_phase(gtk::PropagationPhase::Capture);
        let shell = Rc::downgrade(self);
        input.connect_event(move |input, event| {
            if event.event_type() == gtk::gdk::EventType::KeyPress {
                say_keyboard(|| {
                    let title = input
                        .widget()
                        .and_then(|w| w.downcast::<gtk::Window>().ok())
                        .and_then(|w| w.title())
                        .unwrap_or_default();
                    let key = event
                        .downcast_ref::<gtk::gdk::KeyEvent>()
                        .and_then(|k| k.keyval().name())
                        .unwrap_or_default();
                    format!("the key {key} arrived at the window {title:?}")
                });
            }
            if matches!(
                event.event_type(),
                gtk::gdk::EventType::KeyPress | gtk::gdk::EventType::ButtonPress
            ) && let Some(shell) = shell.upgrade()
            {
                shell.reload_now();
            }
            gtk::glib::Propagation::Proceed
        });
        window.add_controller(input);
    }

    /// Take in what other processes wrote to the font, and report who did.
    pub fn reload_now(&self) {
        let reloaded = {
            let mut guard = self.session.borrow_mut();
            match guard.as_mut().map(|s| s.reload_if_changed()) {
                Some(Ok(change)) => Ok(change),
                Some(Err(e)) => Err(e),
                None => Ok(None),
            }
        };
        match reloaded {
            Ok(Some(change)) => {
                self.show_change(&change);
                self.refresh();
            }
            Ok(None) => {}
            Err(e) => {
                // The shown style was taken out of the family (an agent's
                // `font remove-style`), so the first style is shown instead.
                let left = self
                    .session
                    .borrow()
                    .as_ref()
                    .filter(|s| !s.listed())
                    .and_then(|s| Some((s.store().designspace_path()?.to_path_buf(), s.style())));
                match left {
                    Some((path, style)) if self.open_style(&path, None).is_ok() => {
                        self.last_change
                            .set_label(&trf!("Removed the style {}", style));
                    }
                    _ => self.set_status(&plain_error(tr!("Could not reload the font"), &e)),
                }
            }
        }
    }

    /// Read the session again, and redraw the title, grid and status line.
    /// Every change ends in this block, and it is timed as a whole under
    /// `LOVELETTER_TIMING`.
    pub fn refresh(&self) {
        loveletter_font::timing::timed("app: refresh (grid, status, sheets)", || {
            self.refresh_now()
        });
    }

    fn refresh_now(&self) {
        let guard = self.session.borrow();
        let Some(session) = guard.as_ref() else {
            drop(guard);
            self.set_status(ids::status_no_font());
            self.score.set_label("");
            *self.last_score.borrow_mut() = None;
            self.stop_auto_kern.set_sensitive(false);
            self.redraw_ligature.set_sensitive(false);
            self.join_letters.set_active(false);
            self.natural_variation.set_active(false);
            self.vertical_text.set_active(false);
            self.proportional.set_active(false);
            self.one_pen.set_active(false);
            self.one_pen.set_inconsistent(false);
            self.offer_even_colour(false);
            self.offer_auto_kern_vertical(false);
            self.update_preview();
            self.update_history_items();
            self.refresh_kerning_check();
            return;
        };
        let font = session.font();
        // In a family, the glyphs that this style draws its own way.
        let own = session.overridden();
        // An alternate sits beside the glyph that it stands in for. A base
        // with regional forms gets a badge with their locales.
        let forms = loveletter_font::locale_forms::bases_with_forms(font);
        let specs: Vec<GridCellSpec> = ids::grid_glyphs(font)
            .into_iter()
            .map(|g| GridCellSpec {
                name: g.name.clone(),
                character: g
                    .unicodes
                    .first()
                    .map(|c| c.to_string())
                    .unwrap_or_default(),
                text: ids::glyph_cell_text(&g.name, status_word(g.status), own.contains(&g.name)),
                placeholder: g.status == GlyphStatus::Placeholder,
                sha: outline_sha(g),
                badge: ids::glyph_cell_badge(g, &forms),
                advance: g.advance,
                ascender: font.metrics.ascender,
                descender: font.metrics.descender,
                em: f64::from(font.metrics.upm.max(1)),
            })
            .collect();
        // Which of the new specs differ from what the grid holds now. A
        // refresh replaces only those items, plus the ones that the font now
        // has and the grid does not; the grid fills again only the cells of
        // those items that are on screen.
        let changed: Vec<usize> = {
            let known = self.grid_cells.borrow();
            specs
                .iter()
                .enumerate()
                .filter(|(i, spec)| known.get(*i) != Some(*spec))
                .map(|(i, _)| i)
                .collect()
        };
        let (mut placeholder, mut derived, mut designed) = (0, 0, 0);
        for g in font.glyphs.values() {
            match g.status {
                GlyphStatus::Placeholder => placeholder += 1,
                GlyphStatus::Derived => derived += 1,
                GlyphStatus::Designed => designed += 1,
            }
        }
        let mut status = ids::status_line(font.glyphs.len(), placeholder, derived, designed);
        // Joined forms that an older Loveletter drew: report them next to the
        // counts, so that a font opened after an update shows this before
        // anything is built.
        if loveletter_font::JoinState::of(font).stale() {
            status.push_str("; ");
            status.push_str(&ids::joins_stale_line());
        }
        let title = format!(
            "{} {} \u{2014} {}",
            font.info.family,
            font.info.style_name,
            ids::APP_NAME
        );
        let axes = font.axes.clone();
        // Stopping is offered while there is a run to stop: one that the
        // kerning follows, or one that waits for Auto Kern.
        let kerning_runs = font.auto_kerning.is_some();
        let joined = loveletter_font::cursive::is_joined(font);
        let varies = font.natural_variation.is_some();
        let vertical = font.vertical;
        let proportional = !font.proportional.is_empty();
        let one_pen = !font.weight_policy.is_even_colour();
        let scales_left = loveletter_font::weight_policy::scales_left(font);
        drop(guard);
        self.stop_auto_kern.set_sensitive(kerning_runs);
        self.join_letters.set_active(joined);
        self.natural_variation.set_active(varies);
        self.vertical_text.set_active(vertical);
        self.proportional.set_active(proportional);
        // The box is ticked first and marked mixed after, so the tick
        // reads as the state that the font is in, not as a click.
        self.one_pen.set_active(one_pen);
        self.one_pen.set_inconsistent(scales_left > 0);
        let tip = (scales_left > 0).then(|| ids::one_pen_mixed_reason(scales_left));
        self.one_pen.set_tooltip_text(tip.as_deref());
        self.offer_even_colour(one_pen);
        self.offer_auto_kern_vertical(vertical);
        self.offer_redraw_ligature();

        // Drop the items that the font no longer has, replace the changed ones
        // in place, and append the new ones. A refresh that changed one glyph
        // replaces one item, not the whole grid.
        loveletter_font::timing::timed("app: refresh grid", || {
            let item = |spec: &GridCellSpec| gtk::glib::BoxedAnyObject::new(spec.clone());
            let held = self.grid_store.n_items() as usize;
            if held > specs.len() {
                self.grid_store.splice(
                    specs.len() as u32,
                    (held - specs.len()) as u32,
                    &[] as &[gtk::glib::Object],
                );
            }
            let kept = held.min(specs.len());
            // Runs of neighbouring changed items are replaced together.
            let mut i = 0;
            while i < changed.len() && changed[i] < kept {
                let start = changed[i];
                let mut end = start + 1;
                while i + 1 < changed.len() && changed[i + 1] == end && end < kept {
                    i += 1;
                    end += 1;
                }
                let items: Vec<gtk::glib::BoxedAnyObject> =
                    specs[start..end].iter().map(item).collect();
                self.grid_store
                    .splice(start as u32, (end - start) as u32, &items);
                i += 1;
            }
            if specs.len() > kept {
                let items: Vec<gtk::glib::BoxedAnyObject> =
                    specs[kept..].iter().map(item).collect();
                self.grid_store.extend_from_slice(&items);
            }
            *self.grid_cells.borrow_mut() = specs;
        });
        self.window.set_title(Some(&title));
        self.set_status(&status);
        self.queue_score();
        self.rebuild_style_names();
        self.rebuild_master_names();
        self.axis_sliders.rebuild(&axes);
        loveletter_font::timing::timed("app: refresh preview", || self.update_preview());
        self.update_history_items();
        self.refresh_editor();
        self.refresh_check_view();
        self.refresh_proof_view();
        self.refresh_compare_text_view();
        self.refresh_join_check_view();
        self.refresh_notes_view();
        self.refresh_history_view();
        self.refresh_pairs_view();
        self.refresh_kerning_check();
    }

    /// The kern that the open font gives a pair now: 0 when it has none.
    pub fn kern_of(&self, left: &str, right: &str) -> f64 {
        self.session
            .borrow()
            .as_ref()
            .map_or(0.0, |s| kern_value(s.font(), left, right))
    }

    pub fn has_font(&self) -> bool {
        self.session.borrow().is_some()
    }

    /// Read the font as it is now, for a dialog to fill itself; `None`
    /// without a font.
    pub fn with_font<R>(&self, f: impl FnOnce(&loveletter_font::Font) -> R) -> Option<R> {
        self.session.borrow().as_ref().map(|s| f(s.font()))
    }

    /// The font as it is on disk now, and the source that it builds from, for
    /// a check that builds the font on a background task; `None` without a
    /// font.
    pub fn build_job(&self) -> Option<(loveletter_font::Font, std::path::PathBuf)> {
        // Never build a font that is older than the one on disk.
        self.tick();
        let guard = self.session.borrow();
        let session = guard.as_ref()?;
        Some((
            session.font().clone(),
            session.store().build_path().to_path_buf(),
        ))
    }

    /// Load into memory what kerning stored for the open font's glyphs and
    /// pairs. This runs before the Kerning Check asks for its first queue, so
    /// that a font kerned before is not read all over again.
    pub fn warm_kerning(&self) {
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.warm_kerning();
        }
    }

    /// Request what `check` and `font review` report about the font as it is
    /// now, off the main thread (a review of the whole font takes seconds).
    /// **Fix** in the Check window: run `font review --fix` through the
    /// loveletter command off the main thread, as an agent runs it. Each fix
    /// is its own change, recorded under this window's actor; the window
    /// takes them in as it takes in any agent's edits, and the list follows.
    pub fn check_fix(&self) {
        if self.fix_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        if let Some(view) = self.check.borrow().as_ref() {
            view.set_fixing(true);
        }
        let task = WriteTask::start(place.path().to_path_buf(), move |_commit, _| {
            place
                .review_fix()
                .map(|run| Some(loveletter_format::Worked::Unchanged(run)))
        });
        *self.fix_task.borrow_mut() = Some(task);
    }

    /// The tick: once the fixes ran, say how many did, and read the list
    /// again.
    fn poll_fix(&self) {
        let Some(end) = self.poll_write(&self.fix_task) else {
            return;
        };
        if let Some(view) = self.check.borrow().as_ref() {
            view.set_fixing(false);
        }
        match end {
            WriteEnd::Unchanged(run)
            | WriteEnd::Written(loveletter_format::WorkedOut { extra: run, .. }) => {
                self.set_status(&ids::check_fixed_line(run.applied.len(), run.skipped.len()));
            }
            WriteEnd::Failed(e) => {
                self.set_status(&plain_error(tr!("Could not run the fixes"), &e));
            }
            WriteEnd::Elsewhere(font) => {
                self.set_status(&ids::written_elsewhere_line(&font_label(&font)));
            }
            WriteEnd::Stopped => {}
        }
        self.request_check();
        self.after_write();
    }

    pub fn request_check(&self) {
        let (font, family, reviews) = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            // The findings beside the family's other styles are worked out
            // on the job's thread, because they may read those styles.
            let family = loveletter_compile::family_findings::for_check(
                session.store().designspace_path(),
                session.store().ufo_path(),
            );
            // The review that `font review` keeps, so that after an edit only
            // the glyphs that moved are reviewed again.
            let reviews = loveletter_compile::score_cache::reviews_for_check(
                session.store().build_path().to_path_buf(),
            );
            (session.font().clone(), family, reviews)
        };
        self.check_job
            .borrow_mut()
            .request(font, family, Some(reviews));
        if let Some(view) = self.check.borrow().as_ref() {
            view.set_checking(true);
        }
    }

    /// On the tick: show the rows once they match the font as it is now.
    fn poll_check(&self) {
        let rows = self.check_job.borrow_mut().poll();
        let Some(rows) = rows else {
            return;
        };
        *self.check_rows.borrow_mut() = rows;
        if let Some(view) = self.check.borrow().as_ref() {
            view.set_rows(&self.check_rows_with_release());
            view.set_checking(false);
        }
    }

    /// **Release Check**: read the family as a foundry's gate reads it,
    /// through the loveletter command, off the main thread.
    pub fn check_release(&self) {
        if self.release_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        if let Some(view) = self.check.borrow().as_ref() {
            view.set_releasing(true);
        }
        let task = WriteTask::start(place.path().to_path_buf(), move |_commit, _| {
            place
                .release_check()
                .map(|run| Some(loveletter_format::Worked::Unchanged(run)))
        });
        *self.release_task.borrow_mut() = Some(task);
    }

    /// The tick: once the gate read every style, say what it found and put
    /// its findings at the top of the list.
    fn poll_release(&self) {
        let Some(end) = self.poll_write(&self.release_task) else {
            return;
        };
        if let Some(view) = self.check.borrow().as_ref() {
            view.set_releasing(false);
        }
        match end {
            WriteEnd::Unchanged(run)
            | WriteEnd::Written(loveletter_format::WorkedOut { extra: run, .. }) => {
                self.set_status(&ids::release_check_line(
                    run.findings.len(),
                    run.styles.len(),
                ));
                *self.release_rows.borrow_mut() = run.check_rows();
                if let Some(view) = self.check.borrow().as_ref() {
                    view.set_rows(&self.check_rows_with_release());
                }
            }
            WriteEnd::Failed(e) => {
                self.set_status(&plain_error(tr!("Could not run the release check"), &e));
            }
            WriteEnd::Elsewhere(font) => {
                self.set_status(&ids::written_elsewhere_line(&font_label(&font)));
            }
            WriteEnd::Stopped => {}
        }
    }

    /// The gate's rows, then the check's.
    fn check_rows_with_release(&self) -> Vec<loveletter_font::CheckRow> {
        let mut rows = self.release_rows.borrow().clone();
        rows.extend(self.check_rows.borrow().iter().cloned());
        rows
    }

    /// Whether the Blind Reading dialog is up.
    pub fn reading_open(&self) -> bool {
        self.reading.borrow().is_some()
    }

    /// The folder that the sheets went into last.
    pub fn reading_folder(&self) -> Option<PathBuf> {
        self.reading_folder.borrow().clone()
    }

    /// Keep the Blind Reading dialog's controls while it is up. When it
    /// goes, a run under way still writes its sheets, and its answer is
    /// dropped. A read under way stops; the answers that it saved stay, and
    /// the next Read Sheets reads only the other sheets. A toast says so.
    pub fn set_reading_view(&self, view: Option<Rc<crate::reading::ReadingView>>) {
        if view.is_none() {
            if let Some(stop) = self.reading_stop.borrow_mut().take() {
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
                self.toast(ids::reading_read_stopped());
            }
            self.reading_progress.borrow_mut().take();
            self.reading_task.borrow_mut().take();
        }
        *self.reading.borrow_mut() = view;
    }

    /// A short notice at the foot of the main window, which goes by itself.
    pub fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::new(text));
    }

    /// Write Sheets: `font reading sheets`, run by the loveletter command
    /// off the main thread, as an agent runs it. Nothing in the font changes.
    pub fn reading_write(&self) {
        if self.reading_task.borrow().is_some() {
            return;
        }
        let Some(view) = self.reading.borrow().clone() else {
            return;
        };
        let ask = match view.sheets_ask() {
            Ok(ask) => ask,
            Err(why) => {
                view.set_status(why);
                return;
            }
        };
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        let out = ask.out.clone();
        *self.reading_folder.borrow_mut() = Some(out.clone());
        view.set_busy(true);
        self.reading_scores.set(false);
        *self.reading_task.borrow_mut() = Some(WriteTask::start(
            place.path().to_path_buf(),
            move |_commit, _| {
                place.reading_sheets(&ask).map(|run| {
                    Some(loveletter_format::Worked::Unchanged(ReadingDone::Written(
                        run, out,
                    )))
                })
            },
        ));
    }

    /// Score: `font reading score`, run by the loveletter command off the
    /// main thread. It reads the key and the answer files, not the font.
    pub fn reading_score(&self) {
        if self.reading_task.borrow().is_some() {
            return;
        }
        let Some(view) = self.reading.borrow().clone() else {
            return;
        };
        let (dirs, font, reference) = match view.score_ask() {
            Ok(asked) => asked,
            Err(why) => {
                view.set_status(why);
                return;
            }
        };
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        view.set_busy(true);
        self.reading_scores.set(true);
        *self.reading_task.borrow_mut() = Some(WriteTask::start(
            place.path().to_path_buf(),
            move |_commit, _| {
                place.reading_score(&dirs, &font, &reference).map(|run| {
                    Some(loveletter_format::Worked::Unchanged(ReadingDone::Scored(
                        run,
                    )))
                })
            },
        ));
    }

    /// Read Sheets: `font reading read` on the folder of the sheets, run
    /// by the loveletter command off the main thread with the reader named,
    /// which the settings keep for next time. It reads the key and the
    /// sheets, not the font, and saves the answers beside the sheets as
    /// they come. Closing the dialog stops it.
    pub fn reading_read(&self) {
        if self.reading_task.borrow().is_some() {
            return;
        }
        let Some(view) = self.reading.borrow().clone() else {
            return;
        };
        let (folder, reader) = match view.read_ask() {
            Ok(asked) => asked,
            Err(why) => {
                view.set_status(why);
                return;
            }
        };
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        // The reader typed is kept, as `settings set reader` keeps it. The
        // settings are a convenience: a failure to save them stops nothing.
        if loveletter_font::Settings::load().reader.as_deref() != Some(reader.as_str()) {
            let _ = loveletter_font::Settings::update(|s| s.reader = Some(reader.clone()));
        }
        let sheets = ids::reading_sheet_count(&folder);
        *self.reading_progress.borrow_mut() = Some((folder.clone(), sheets));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        *self.reading_stop.borrow_mut() = Some(stop.clone());
        view.set_busy(true);
        view.show_reading(ids::reading_sheets_answered(&folder), sheets);
        self.reading_scores.set(false);
        *self.reading_task.borrow_mut() = Some(WriteTask::start(
            place.path().to_path_buf(),
            move |_commit, _| {
                let done = match place.reading_read(&folder, &reader, &stop)? {
                    Some(run) => ReadingDone::Read(run, folder),
                    None => ReadingDone::Stopped,
                };
                Ok(Some(loveletter_format::Worked::Unchanged(done)))
            },
        ));
    }

    /// The tick: once a run of the Blind Reading dialog ends, show what it
    /// wrote or found, or why it could not. While Read Sheets runs, the bar
    /// and the status line count the sheets that have answers.
    fn poll_reading(&self) {
        let Some(end) = self.poll_write(&self.reading_task) else {
            if let Some((folder, sheets)) = self.reading_progress.borrow().as_ref()
                && let Some(view) = self.reading.borrow().as_ref()
            {
                view.show_reading(ids::reading_sheets_answered(folder), *sheets);
            }
            return;
        };
        let reading = self.reading_progress.borrow_mut().take().is_some();
        self.reading_stop.borrow_mut().take();
        self.reading_task.borrow_mut().take();
        let Some(view) = self.reading.borrow().clone() else {
            return;
        };
        view.set_busy(false);
        let done = match end {
            WriteEnd::Unchanged(done)
            | WriteEnd::Written(loveletter_format::WorkedOut { extra: done, .. }) => done,
            WriteEnd::Failed(e) => {
                let failed = if reading {
                    tr!("Could not read the sheets")
                } else if self.reading_scores.get() {
                    tr!("Could not score the answers")
                } else {
                    tr!("Could not write the sheets")
                };
                view.set_status(&plain_error(failed, &e));
                return;
            }
            WriteEnd::Elsewhere(font) => {
                view.set_status(&ids::written_elsewhere_line(&font_label(&font)));
                return;
            }
            WriteEnd::Stopped => return,
        };
        match done {
            ReadingDone::Written(run, out) => view.show_written(&run, &out),
            ReadingDone::Scored(run) => view.show_score(&run),
            ReadingDone::Read(run, folder) => view.show_read(&run, &folder),
            ReadingDone::Stopped => view.set_status(ids::reading_read_stopped()),
        }
    }

    pub fn set_compare_chars_view(&self, view: Option<crate::compare_chars::CompareCharsView>) {
        *self.compare_chars.borrow_mut() = view;
    }

    /// **Compare** in the Compare Characters dialog: run `font compare`
    /// through the loveletter command off the main thread, as an agent runs
    /// it. Nothing in the font changes.
    pub fn run_compare_chars(&self) {
        if self.compare_chars_task.borrow().is_some() {
            return;
        }
        let Some((fonts, set)) = self
            .compare_chars
            .borrow()
            .as_ref()
            .map(|v| (v.fonts(), v.set()))
        else {
            return;
        };
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        let picture =
            std::env::temp_dir().join(format!("loveletter-compare-{}.png", std::process::id()));
        if let Some(view) = self.compare_chars.borrow().as_ref() {
            view.set_status(tr!("Comparing\u{2026}"));
        }
        let task = WriteTask::start(place.path().to_path_buf(), move |_commit, _| {
            place
                .compare_characters(&fonts, set.as_deref(), COMPARE_ROWS, &picture)
                .map(|run| Some(loveletter_format::Worked::Unchanged(run)))
        });
        *self.compare_chars_task.borrow_mut() = Some(task);
    }

    /// The tick: once the command has run, show its rows and its picture.
    fn poll_compare_chars(&self) {
        let Some(end) = self.poll_write(&self.compare_chars_task) else {
            return;
        };
        let view = self.compare_chars.borrow();
        let Some(view) = view.as_ref() else {
            return;
        };
        match end {
            WriteEnd::Unchanged(run)
            | WriteEnd::Written(loveletter_format::WorkedOut { extra: run, .. }) => {
                let used = run.fonts.iter().filter(|f| f.characters > 0).count();
                view.set_status(&ids::compare_chars_status(run.compared, used));
                view.set_rows(&run.rows);
                if let Some(file) = &run.sheet {
                    view.set_picture(&file.path);
                }
            }
            WriteEnd::Failed(e) => {
                view.set_status(&plain_error(tr!("Could not compare the characters"), &e));
            }
            WriteEnd::Elsewhere(font) => {
                view.set_status(&ids::written_elsewhere_line(&font_label(&font)));
            }
            WriteEnd::Stopped => {}
        }
    }

    pub fn compare_text_view(&self) -> Option<Rc<crate::compare_text::CompareTextView>> {
        self.compare_text.borrow().clone()
    }

    pub fn set_compare_text_view(&self, view: Option<Rc<crate::compare_text::CompareTextView>>) {
        *self.compare_text.borrow_mut() = view;
    }

    /// What the Compare Text window opens with: the family's styles, first
    /// style first, and the preview's text (or its default). `None` without
    /// a font.
    pub fn compare_text_start(&self) -> Option<(Vec<String>, String)> {
        let guard = self.session.borrow();
        let session = guard.as_ref()?;
        let mut styles: Vec<String> = session.styles().into_iter().map(|s| s.name).collect();
        if styles.is_empty() {
            styles.push(session.style());
        }
        let mut text = self.preview_text.text().to_string();
        if text.is_empty() {
            text = ids::PREVIEW_DEFAULT_TEXT.to_owned();
        }
        Some((styles, text))
    }

    /// Set the Compare Text window's rows: `render rows` through the
    /// loveletter command off the main thread, as an agent runs it. Nothing
    /// in the font changes. One run at a time: a request while one runs is
    /// kept, and the rows are set again when it ends.
    pub fn request_compare_text(&self) {
        let Some(view) = self.compare_text_view() else {
            return;
        };
        if self.compare_text_task.borrow().is_some() {
            self.compare_text_again.set(true);
            return;
        }
        self.compare_text_again.set(false);
        let text = view.text();
        if text.trim().is_empty() {
            view.set_status(tr!("Type the text to set in every row."));
            return;
        }
        let rows = view.rows();
        if rows.is_empty() {
            view.set_status(tr!("Add a row to set the text in."));
            return;
        }
        let Some(place) = self.session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        let size = view.size();
        let picture = view.next_picture();
        *self.compare_text_picture.borrow_mut() = Some(picture.clone());
        view.set_status(ids::compare_text_busy());
        let task = WriteTask::start(place.path().to_path_buf(), move |_commit, _| {
            place
                .text_rows(&text, &rows, size, &picture)
                .map(|run| Some(loveletter_format::Worked::Unchanged(run)))
        });
        *self.compare_text_task.borrow_mut() = Some(task);
    }

    /// The tick: once the command has run, show its picture, then set the
    /// rows again if they changed meanwhile.
    fn poll_compare_text(&self) {
        let Some(end) = self.poll_write(&self.compare_text_task) else {
            return;
        };
        let asked = self.compare_text_picture.borrow_mut().take();
        if let Some(view) = self.compare_text_view() {
            match end {
                WriteEnd::Unchanged(run)
                | WriteEnd::Written(loveletter_format::WorkedOut { extra: run, .. }) => {
                    view.show(&run);
                }
                WriteEnd::Failed(e) => {
                    view.set_status(&plain_error(tr!("Could not set the rows"), &e));
                    if let Some(asked) = &asked {
                        view.forget_picture(asked);
                    }
                }
                WriteEnd::Elsewhere(_) | WriteEnd::Stopped => {}
            }
        } else if let Some(asked) = asked {
            // The window closed while the command ran: its picture goes.
            let _ = std::fs::remove_file(asked);
        }
        if self.compare_text_again.get() {
            self.request_compare_text();
        }
    }

    /// The font changed, here or in another process: the rows follow.
    fn refresh_compare_text_view(&self) {
        if self.compare_text.borrow().is_some() {
            self.request_compare_text();
        }
    }

    pub fn set_check_view(&self, view: Option<crate::check::CheckView>) {
        if view.is_none() {
            self.release_rows.borrow_mut().clear();
        }
        *self.check.borrow_mut() = view;
    }

    pub fn set_proof_view(&self, view: Option<crate::proof::ProofView>) {
        *self.proof.borrow_mut() = view;
    }

    /// Proof the family as it is now, off the main thread. This does exactly
    /// what `loveletter font proof` does, or `font proof --against` while the
    /// dialog names a built font.
    pub fn request_proof(&self) {
        let family = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_format::proof_family(session.store(), session.font(), false)
        };
        let proof = self.proof.borrow();
        let Some(view) = proof.as_ref() else {
            return;
        };
        let against = view
            .against_path()
            .map(|path| loveletter_render::AgainstRequest {
                style: loveletter_compile::built_style_name(&path).ok().flatten(),
                path,
                set: loveletter_compile::reference_setting,
            });
        match family {
            Ok(family) => {
                self.proof_job
                    .borrow_mut()
                    .request(loveletter_render::ProofRequest {
                        root: family.root,
                        styles: family.styles,
                        against,
                    });
                view.set_busy();
            }
            Err(e) => view.show_error(&plain_error(tr!("Could not proof the font"), &e)),
        }
    }

    /// On the tick: show the proof once it is ready.
    fn poll_proof(&self) {
        let Some(shown) = self.proof_job.borrow_mut().poll() else {
            return;
        };
        if let Some(view) = self.proof.borrow().as_ref() {
            match shown {
                Ok(shown) => view.show(&shown),
                Err(e) => view.show_error(&plain_error(tr!("Could not proof the font"), &e)),
            }
        }
    }

    /// The font changed, here or in another process: update the proof.
    fn refresh_proof_view(&self) {
        if self.proof.borrow().is_some() {
            self.request_proof();
        }
    }

    pub fn set_join_check_view(&self, view: Option<crate::join_check::JoinCheckView>) {
        // A Join Check that closes leaves no reading running.
        if let Some(gone) = self.join_check.replace(view) {
            gone.cancel_legibility();
        }
    }

    /// The font changed: update the join scores, as `font join check` gives them.
    pub fn refresh_join_check_view(&self) {
        if self.join_check.borrow().is_none() {
            return;
        }
        let check = self.with_font(|f| {
            loveletter_font::cursive::join_check(f, Some(crate::join_check::ROWS))
                .map(|check| (check, f.clone()))
        });
        match check {
            Some(Ok((check, font))) => {
                if let Some(view) = self.join_check.borrow().as_ref() {
                    view.set_check(&check, loveletter_font::JoinState::of(&font).stale());
                    let marks = loveletter_font::join_marks::marks(&font);
                    view.set_learned(&ids::join_check_marks(&marks));
                    view.set_can_clear(!marks.marks.is_empty());
                    // The recogniser takes seconds, so it runs on its own thread.
                    view.read_legibility(font);
                }
            }
            Some(Err(e)) => self.set_status(&plain_error(tr!("Join Check"), &e)),
            None => {}
        }
    }

    /// A thumb in Join Check: mark the pair good or bad by eye, or remove the
    /// mark, as `font join mark` does. One undo step.
    pub fn mark_join(
        &self,
        left: &str,
        right: &str,
        verdict: loveletter_font::join_marks::JoinVerdict,
    ) {
        let op = self
            .with_font(|f| loveletter_font::join_marks::toggle_op(f, left, right, verdict, ACTOR));
        let outcome = match op {
            Some(Ok(op)) => self.glyph_execute(op),
            Some(Err(e)) => Err(e),
            None => return,
        };
        if let Err(e) = outcome {
            self.set_status(&plain_error(tr!("Join Check"), &e));
        }
    }

    /// Connect: lengthen the leaving letter's exit stroke until the pair's
    /// ink meets, as `font join connect` does, in one undo step. The status
    /// line gives the pair's score before and after.
    pub fn connect_join(&self, left: &str, right: &str) {
        let failed = tr!("Could not connect the pair");
        let plan = match self.with_font(|f| loveletter_font::cursive::connect(f, left, right)) {
            Some(Ok(plan)) => plan,
            Some(Err(e)) => return self.set_status(&plain_error(failed, &e)),
            None => return,
        };
        let Some(op) = plan.op else {
            return self.set_status(&ids::join_already_connected_line(left, right));
        };
        if let Err(e) = self.glyph_execute(op) {
            return self.set_status(&plain_error(failed, &e));
        }
        match self.with_font(|f| loveletter_font::cursive::score_pair(f, left, right)) {
            Some(Ok(after)) => self.set_last_change(&ids::join_connected_line(
                left,
                right,
                plan.before.score,
                after.score,
            )),
            Some(Err(e)) => self.set_status(&plain_error(failed, &e)),
            None => {}
        }
    }

    /// Learn from My Marks: fit the join scores to the marks, as `font join
    /// learn` does, in one undo step. The dialog then reports how well the
    /// scores agree with the marks, and which other pairs are probably bad.
    /// Clear Marks: every mark taken away, as `font join marks --clear`
    /// does, in one undo step.
    pub fn clear_join_marks(&self) {
        let Some((count, op)) = self.with_session(|session| {
            (
                session.font().join_marks.len(),
                loveletter_font::join_marks::clear_op(session.font(), session.actor()),
            )
        }) else {
            return;
        };
        let Some(op) = op else {
            return;
        };
        match self.op_execute(op, tr!("Could not clear the marks")) {
            Ok(()) => self.set_last_change(&ids::join_marks_cleared_line(count)),
            Err(text) => self.set_status(&text),
        }
    }

    pub fn learn_join_marks(&self) {
        let learned = match self.with_font(loveletter_font::join_marks::learn) {
            Some(l) => l,
            None => return,
        };
        let outcome = learned.and_then(|learned| {
            self.glyph_execute(Op::SetJoinWeights {
                weights: Some(learned.weights.clone()),
            })
            .map(|()| learned)
        });
        let text = match outcome {
            Ok(learned) => ids::join_check_learned(&learned),
            Err(e) => {
                let text = plain_error(tr!("Learn from My Marks"), &e);
                self.set_status(&text);
                text
            }
        };
        if let Some(view) = self.join_check.borrow().as_ref() {
            view.set_learned(&text);
        }
    }

    /// The font changed, here or in another process: update the Check list.
    /// The font changed: the list follows, and the gate's findings, which
    /// were of the old build, go.
    fn refresh_check_view(&self) {
        self.release_rows.borrow_mut().clear();
        if self.check.borrow().is_some() {
            self.request_check();
        }
    }

    /// The master that the preview picker names; `Default` is the font's own
    /// style.
    fn selected_master(&self) -> String {
        self.master_names
            .string(self.preview_master.selected())
            .map(|s| s.to_string())
            .unwrap_or_else(|| ids::PREVIEW_DEFAULT_MASTER.to_owned())
    }

    /// Make the picker list the font's own style and every master. The chosen
    /// one stays chosen while it exists.
    fn rebuild_master_names(&self) {
        let wanted: Vec<String> = {
            let guard = self.session.borrow();
            std::iter::once(ids::PREVIEW_DEFAULT_MASTER.to_owned())
                .chain(
                    guard
                        .as_ref()
                        .map(|s| {
                            s.font()
                                .masters
                                .iter()
                                .map(|m| m.name.clone())
                                .collect::<Vec<String>>()
                        })
                        .unwrap_or_default(),
                )
                .collect()
        };
        let current: Vec<String> = (0..self.master_names.n_items())
            .filter_map(|i| self.master_names.string(i).map(|s| s.to_string()))
            .collect();
        if current == wanted {
            return;
        }
        let selected = self.selected_master();
        let additions: Vec<&str> = wanted.iter().map(String::as_str).collect();
        self.master_names
            .splice(0, self.master_names.n_items(), &additions);
        let index = wanted.iter().position(|n| *n == selected).unwrap_or(0);
        self.preview_master.set_selected(index as u32);
    }

    /// The axes lines and the masters list, as the dialog and the CLI spell them.
    pub fn masters_lines(&self) -> (String, String) {
        let guard = self.session.borrow();
        let Some(session) = guard.as_ref() else {
            return (String::new(), ids::masters_value(&[], &[]));
        };
        let font = session.font();
        let axes: Vec<String> = font
            .axes
            .iter()
            .map(|a| ids::axis_line(&a.name, &a.tag, a.minimum, a.default, a.maximum))
            .collect();
        let masters: Vec<String> = font
            .masters
            .iter()
            .map(|m| {
                let location: Vec<(String, f64)> =
                    m.location.iter().map(|(k, v)| (k.clone(), *v)).collect();
                ids::master_line(&m.name, &location, m.style.pen.width)
            })
            .collect();
        (axes.join("\n"), ids::masters_value(&axes, &masters))
    }

    /// Run one font-level op from the masters dialog. A refusal, if any,
    /// comes back as a sentence for the dialog to show.
    fn masters_op(&self, op: Op, done: &str, failed: &str) -> Result<(), String> {
        if self.session.borrow().is_none() {
            return Err(tr!("Open or create a font first.").into());
        }
        let (done, failed) = (done.to_owned(), failed.to_owned());
        self.edit_told(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.last_change.set_label(&done);
                    this.refresh();
                    Ok(())
                }
                Err(e) => Err(plain_error(&failed, &e)),
            },
            |this, text| this.set_status(&text),
        )
    }

    pub fn masters_set_axes(&self, text: &str) -> Result<(), String> {
        let mut axes = Vec::new();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let Some((name, tag, minimum, default, maximum)) = ids::parse_axis_line(line) else {
                return Err(trf!(
                    "Could not read the axis `{}`. Write it as: name tag minimum default maximum, like `Weight wght 400 400 700`.",
                    line.trim()
                ));
            };
            axes.push(loveletter_font::Axis {
                name,
                tag,
                minimum,
                default,
                maximum,
            });
        }
        let count = axes.len();
        self.masters_op(
            Op::SetAxes { axes },
            &trf!("Set {} axes", count),
            tr!("Could not set the axes"),
        )
    }

    pub fn master_set(&self, name: &str, location: &str, pen_width: &str) -> Result<(), String> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(tr!("Give the master a name, like Bold.").into());
        }
        let Some(location) = ids::parse_location_line(location) else {
            return Err(tr!("Write the location as axis and value, like `Weight 700`.").into());
        };
        let Ok(width) = pen_width.trim().parse::<f64>() else {
            return Err(tr!("Write the pen width as a number, like 130.").into());
        };
        let style = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Err(tr!("Open or create a font first.").into());
            };
            let mut style = session.font().style.clone();
            style.pen.width = width;
            style
        };
        let master = loveletter_font::Master {
            name: name.clone(),
            location: location.into_iter().collect(),
            style,
        };
        self.masters_op(
            Op::SetMaster { master },
            &trf!("Set master {}", name),
            tr!("Could not set the master"),
        )
    }

    pub fn master_remove(&self, name: &str) -> Result<(), String> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(tr!("Name the master to remove.").into());
        }
        self.masters_op(
            Op::RemoveMaster { name: name.clone() },
            &trf!("Removed master {}", name),
            tr!("Could not remove the master"),
        )
    }

    /// Lay the preview text out with the open font and draw it. Without a
    /// font the canvas is empty and reports `layout:-`.
    pub fn update_preview(&self) {
        let text = self.preview_text.text().to_string();
        let master = self.selected_master();
        let (on, language) = self.preview_features_on();
        let mut shown_on = Vec::new();
        let mut shown_language = None;
        let mut column_pairs: Option<usize> = None;
        let guard = self.session.borrow();
        let (scene, value) = match guard.as_ref() {
            Some(session) => {
                // Axis sliders take precedence over the master popup only after
                // the person has dragged one. Until then, the preview is drawn
                // with the named master (or the font's own style). The font's
                // own style is the font that the session already holds, so it
                // is borrowed, not cloned: a refresh should not copy the whole
                // font to lay a line out.
                let own = session.font();
                let drawn: Cow<'_, loveletter_font::Font> = if self.axis_sliders.touched() {
                    Cow::Owned(
                        loveletter_font::interpolate(own, &self.axis_sliders.location())
                            .unwrap_or_else(|_| own.clone()),
                    )
                } else if master == ids::PREVIEW_DEFAULT_MASTER || master == own.info.style_name {
                    Cow::Borrowed(own)
                } else {
                    Cow::Owned(
                        loveletter_font::drawn_as(own, &master).unwrap_or_else(|_| own.clone()),
                    )
                };
                let font = &drawn;
                // The features ticked in the popover that the font still has
                // alternates under. The button's label names them.
                let shipped = loveletter_font::alternates::features(session.font());
                shown_on = on
                    .into_iter()
                    .filter(|f| shipped.iter().any(|s| s.tag == f.tag()))
                    .collect();
                shown_language = language.filter(|l| {
                    shipped
                        .iter()
                        .any(|s| s.language.as_deref() == Some(l.as_str()))
                });
                // Vertical: a column, as `render text --vertical` sets it.
                if self.preview_vertical.is_active() {
                    let columns =
                        break_columns(font, &text, None, &shown_on, shown_language.as_deref());
                    let scene = column_scene(
                        font,
                        &columns,
                        natural_line_height(font),
                        None,
                        &SceneOptions::SHAPE,
                    )
                    .ok()
                    .map(|(scene, _)| scene);
                    // The vertical kerns the column sets, named and counted
                    // as `render text --vertical` names and counts them.
                    column_pairs = Some(
                        columns
                            .iter()
                            .map(|c| loveletter_font::vertical_kerning::column_pairs(font, c))
                            .sum(),
                    );
                    (
                        scene,
                        ids::preview_column_value(&columns_sha(font, &columns)),
                    )
                } else {
                    let layout = loveletter_font::layout_text_in(
                        font,
                        &text,
                        &shown_on,
                        shown_language.as_deref(),
                    );
                    (
                        text_scene(font, &layout, &SceneOptions::SHAPE).ok(),
                        ids::preview_value(&layout_sha(font, &layout)),
                    )
                }
            }
            None => (None, ids::preview_value("-")),
        };
        drop(guard);
        self.features_button.set_label(&ids::preview_features_title(
            &shown_on,
            shown_language.as_deref(),
        ));
        *self.preview_scene.borrow_mut() = scene;
        match column_pairs {
            Some(pairs) => {
                let caption = ids::column_pairs_caption(pairs);
                // `set_label` carries the text as the label's accessible
                // name, where the driver reads the value.
                self.preview_vertical_pairs.set_label(&caption);
                self.preview_vertical_pairs.set_visible(true);
            }
            None => self.preview_vertical_pairs.set_visible(false),
        }
        self.preview
            .update_property(&[Property::Description(&value)]);
        self.preview.queue_draw();
    }

    pub fn set_status(&self, text: &str) {
        self.status.set_label(text);
    }

    /// The file that the open font is kept in, by which the preview's
    /// features are remembered: the family's designspace, or the style's UFO.
    fn open_font_file(&self) -> Option<PathBuf> {
        self.session.borrow().as_ref().map(|s| {
            let store = s.store();
            store
                .designspace_path()
                .unwrap_or_else(|| store.ufo_path())
                .to_path_buf()
        })
    }

    /// The features that the preview has on for the open font, in the order
    /// that they apply, and the language of its text.
    fn preview_features_on(&self) -> PreviewFeatures {
        let Some(file) = self.open_font_file() else {
            return PreviewFeatures::default();
        };
        self.preview_features
            .borrow()
            .get(&file)
            .cloned()
            .unwrap_or_default()
    }

    /// Change the open font's preview features and language, then lay the
    /// line out again.
    fn edit_preview_features(&self, edit: impl FnOnce(&mut PreviewFeatures)) {
        let Some(file) = self.open_font_file() else {
            return;
        };
        edit(self.preview_features.borrow_mut().entry(file).or_default());
        self.update_preview();
    }

    /// Fill the Features popover as it opens: one checkbox per feature that
    /// the font has alternates under, a language popup when the font has a
    /// language's own forms, and Add Standard Features. While the font has no
    /// alternates, the popover shows a hint.
    fn fill_preview_features(self: &Rc<Self>) {
        while let Some(child) = self.features_list.first_child() {
            self.features_list.remove(&child);
        }
        let all = self
            .with_font(loveletter_font::alternates::features)
            .unwrap_or_default();
        // `locl` follows the language of the text, not a switch, so its
        // languages go in a popup of their own.
        let locl = loveletter_font::AlternateFeature::Locl.tag();
        let languages: Vec<String> = all
            .iter()
            .filter(|f| f.tag == locl)
            .filter_map(|f| f.language.clone())
            .collect();
        let summaries: Vec<_> = all.into_iter().filter(|f| f.tag != locl).collect();
        let (on, language) = self.preview_features_on();
        if summaries.is_empty() && languages.is_empty() {
            let hint = gtk::Label::builder()
                .label(tr!(
                    "No alternates yet. Make Alternate\u{2026} in the main menu adds one."
                ))
                .wrap(true)
                .max_width_chars(32)
                .xalign(0.0)
                .css_classes(vec!["dim-label"])
                .build();
            identify(&hint, ids::PREVIEW_FEATURES_EMPTY);
            self.features_list.append(&hint);
        }
        for summary in &summaries {
            let Ok(feature) = loveletter_font::AlternateFeature::parse(&summary.tag) else {
                continue;
            };
            let check = gtk::CheckButton::with_label(&ids::feature_display_name(summary));
            check.set_active(on.contains(&feature));
            check.set_hexpand(true);
            identify(&check, &ids::preview_feature(&summary.tag));
            let shell = self.clone();
            check.connect_toggled(move |c| shell.set_preview_feature(feature, c.is_active()));
            let tag = gtk::Label::builder()
                .label(summary.tag.as_str())
                .css_classes(vec!["dim-label", "caption"])
                .build();
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            row.append(&check);
            row.append(&tag);
            self.features_list.append(&row);
        }
        if !languages.is_empty() {
            let language_titles: Vec<String> =
                languages.iter().map(|l| ids::locale_title(l)).collect();
            let mut titles: Vec<&str> = vec![ids::preview_language_none()];
            titles.extend(language_titles.iter().map(String::as_str));
            let popup = gtk::DropDown::from_strings(&titles);
            let selected = language
                .as_ref()
                .and_then(|l| languages.iter().position(|x| x == l))
                .map_or(0, |i| i + 1);
            popup.set_selected(selected as u32);
            popup.set_tooltip_text(Some(tr!("Language of the preview text")));
            popup.set_hexpand(true);
            identify(&popup, ids::PREVIEW_LANGUAGE);
            let shell = self.clone();
            popup.connect_selected_notify(move |p| {
                let language = (p.selected() as usize)
                    .checked_sub(1)
                    .and_then(|i| languages.get(i).cloned());
                shell.edit_preview_features(|(_, l)| *l = language);
            });
            let caption = gtk::Label::builder()
                .label(tr!("Language"))
                .xalign(0.0)
                .build();
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            row.append(&caption);
            row.append(&popup);
            self.features_list.append(&row);
        }
        // Standard features that the font's own glyphs can give, one press
        // away.
        let add = gtk::Button::builder()
            .label(tr!("Add Standard Features\u{2026}"))
            .margin_top(4)
            .build();
        identify(&add, ids::PREVIEW_ADD_FEATURES);
        let shell = self.clone();
        add.connect_clicked(move |_| {
            if let Some(popover) = shell.features_button.popover() {
                popover.popdown();
            }
            crate::add_features::show(shell.clone());
        });
        self.features_list.append(&add);
    }

    /// A feature's checkbox: lay out the preview with its alternates on or
    /// off, as `layout --features` does.
    fn set_preview_feature(&self, feature: loveletter_font::AlternateFeature, on: bool) {
        let order = loveletter_font::feature_order();
        self.edit_preview_features(|(set, _)| {
            set.retain(|f| *f != feature);
            if on {
                set.push(feature);
                set.sort_by_key(|f| order.iter().position(|o| o == f));
            }
        });
    }
}

/// An error as a sentence for the UI: what happened, then what to do.
/// What a note is about, as the Notes dialog names it.
fn note_target_label(target: &NoteTarget) -> String {
    match target {
        NoteTarget::Glyph { glyph } => ids::note_target_glyph(glyph),
        NoteTarget::Handle { glyph, handle } => ids::note_target_handle(handle, glyph),
        NoteTarget::Region {
            glyph,
            x,
            y,
            width,
            height,
        } => ids::note_target_region(*x, *y, *width, *height, glyph),
        NoteTarget::TextRun { text, .. } => ids::note_target_text(text),
    }
}

pub fn plain_error(what: &str, e: &Error) -> String {
    match &e.hint {
        // The font crates write their messages in English. The reason and the
        // next step are shown in the app's language.
        Some(hint) => trf!(
            "{}: {}. {}",
            what,
            loveletter_ui_text::message(&e.message),
            loveletter_ui_text::message(hint)
        ),
        None => trf!("{}: {}", what, loveletter_ui_text::message(&e.message)),
    }
}

/// A number typed in a field, or `None` for an empty field (keeps current).
pub fn parse_optional<T: std::str::FromStr>(text: &str) -> Option<T> {
    let text = text.trim();
    if text.is_empty() {
        None
    } else {
        text.parse().ok()
    }
}

/// A number without a pointless `.0`, as the CLI spells it.
pub fn trim_number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// The lowercase word that every surface uses for a glyph's status.
fn status_word(status: GlyphStatus) -> &'static str {
    match status {
        GlyphStatus::Placeholder => "placeholder",
        GlyphStatus::Derived => "derived",
        GlyphStatus::Designed => "designed",
    }
}

/// The grid's child on screen whose name label is `id` (`glyph-cell-<name>`):
/// the cell that `grid::empty_cell` made, filled for that glyph. A cell that
/// is not on screen has no child.
fn grid_cell(grid: &gtk::GridView, id: &str) -> Option<gtk::Widget> {
    let mut child = grid.first_child();
    while let Some(c) = child {
        let label = c
            .first_child()
            .and_then(|cell| crate::grid::cell_label(&cell));
        if label.is_some_and(|l| l.widget_name() == id) {
            return Some(c);
        }
        child = c.next_sibling();
    }
    None
}

/// Present `dialog` over `parent`, named for a screen reader by its title.
/// From libadwaita 1.6 on, the dialog's own accessible node is a dialog named
/// by its title. libadwaita 1.5 keeps that node private and unnamed. There
/// the dialog's content, which is in the tree exactly while the dialog is
/// open, takes the title as its name.
pub fn present_named(dialog: &impl IsA<adw::Dialog>, parent: &impl IsA<gtk::Widget>) {
    let dialog = dialog.upcast_ref::<adw::Dialog>();
    if (adw::major_version(), adw::minor_version()) < (1, 6)
        && let Some(content) = dialog.child()
    {
        content.update_property(&[Property::Label(&dialog.title())]);
    }
    // A closed dialog gives the focus back to the widget that held it when the
    // dialog opened. For a dialog opened from the primary menu, that is the
    // menu's item, hidden by then, and GTK sent every key to it: no shortcut
    // (Ctrl+P, Ctrl+Z) worked until the person clicked in the window. So once
    // the dialog has given the focus back, a focus that is not on screen is
    // cleared, and the window takes the keys.
    if let Some(window) = parent
        .root()
        .and_then(|root| root.downcast::<gtk::Window>().ok())
    {
        dialog.connect_closed(move |_| {
            let window = window.clone();
            gtk::glib::idle_add_local_once(move || {
                if gtk::prelude::GtkWindowExt::focus(&window)
                    .is_some_and(|focus| !focus.is_mapped())
                {
                    gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
                }
            });
        });
    }
    dialog.present(Some(parent));
}
