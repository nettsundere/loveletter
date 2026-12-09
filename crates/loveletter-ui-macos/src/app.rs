//! AppKit application: menu bar, main window, specimen grid, status label.
//!
//! All `unsafe` here is AppKit message sending through objc2; each block
//! states why the call is sound.

use loveletter_ui_text::{tr, trf};
use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;

use loveletter_font::model::{NoteStatus, NoteTarget};
use loveletter_font::{
    Anchor, Error, FontInfo, FontStore, Metrics, Op, RecentFonts, Settings, WaitNotice, layout_text,
};
use loveletter_format::{FamilySession, UfoStore};
use loveletter_render::{
    SceneOptions, break_columns, column_pair_scene, column_scene, columns_sha, layout_sha,
    natural_line_height, outline_sha, text_scene,
};
use loveletter_ui_ids as ids;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AllocAnyThread, ClassType, Message};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::NSPopoverDelegate;
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate,
    NSBackingStoreType, NSButton, NSCollectionView, NSCollectionViewDelegate,
    NSCollectionViewFlowLayout, NSCollectionViewScrollPosition, NSColor,
    NSControlTextEditingDelegate, NSImage, NSIndexPathNSCollectionViewAdditions, NSMenu,
    NSMenuItem, NSMenuItemValidation, NSModalResponseOK, NSOpenPanel, NSSavePanel, NSScrollView,
    NSTextAlignment, NSTextField, NSTextFieldDelegate, NSUserInterfaceItemIdentifier, NSWindow,
    NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSBundle, NSData, NSEdgeInsets, NSIndexPath, NSInteger,
    NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSRectFromString, NSSet, NSSize,
    NSString, NSTimer, NSURL, ns_string,
};

use crate::about::AboutWindow;
use crate::add_template::{AddTemplateSheet, TemplateChoice};
use crate::advance::AdvanceSheet;
use crate::anchors::AnchorsSheet;
use crate::aperture::ApertureSheet;
use crate::auto_layout;
use crate::boxes::BoxesWindow;
use crate::check::CheckSheet;
use crate::compare::CompareSheet;
use crate::compare_chars::CompareCharsSheet;
use crate::compare_text::CompareTextWindow;
use loveletter_ui_ids::boxes::{command_result, propose_boxes, read_boxes_file, write_boxes_file};

/// The name that this app gives its sessions. The font crate counts the marks
/// made under it as the person's own, as it does for every name on its list.
const ACTOR: &str = loveletter_font::join_marks::MACOS_APP;

/// How many characters the Compare Characters sheet lists and draws.
const COMPARE_ROWS: usize = 48;
use crate::compose_ligatures::ComposeSheet;
use crate::editor::EditorWindow;
use crate::export::ExportSheet;
use crate::glyph_copy::CopySheet;
use crate::hint_check::HintCheckSheet;
use crate::history::{HistoryRow, HistorySheet};
use crate::import_font::ImportSheet;
use crate::join_check::JoinCheckSheet;
use crate::kern::KernSetSheet;
use crate::kern_voice::VoiceSheet;
use crate::kerning_check::{KerningCheckSheet, KerningCheckSitting, kern_number};
use crate::masters::MastersSheet;
use crate::metrics::MetricsSheet;
use crate::monospace::MonospaceSheet;
use crate::notes::{NoteRow, NotesSheet};
use crate::overshoot::OvershootSheet;
use crate::preview::PreviewView;
use crate::proof::ProofSheet;
use crate::rename::RenameSheet;
use crate::reordering::ReorderingSheet;
use crate::sample_phrases::SamplePhrasesSheet;
use crate::shaping::ShapingSheet;
use crate::sidebearings::SidebearingsSheet;
use crate::transform::TransformSheet;
use crate::unicodes::UnicodesSheet;
use crate::web_specimen::WebSpecimenSheet;

use crate::cell::{CELL_HEIGHT, CELL_WIDTH, CellContent, GlyphItem};
use crate::new_font::{NewFontSheet, default_folder};
use crate::new_glyph::NewGlyphSheet;
use crate::overview::GlyphOverview;

/// Natural Variation, drawing its variants in advance: the task, how many
/// variants it has drawn out of the total, and the variation that it draws.
type VariationTask = (
    loveletter_font::BackgroundTask<bool>,
    std::sync::Arc<(
        std::sync::atomic::AtomicUsize,
        std::sync::atomic::AtomicUsize,
    )>,
    loveletter_font::natural_variation::NaturalVariation,
);

/// Work that ends in a write (Even the Colour, Auto Kern). A session of its
/// own works it out and writes it off the main thread, as an agent's command
/// would (see `loveletter_format::SessionPlace`). The fields hold the task
/// and its progress (done of total) where the work can report it. Once the
/// work has written, they also hold what it wrote, until this window takes it
/// in, and how many ticks the window has waited for that. The main thread only
/// follows the write, as it follows any other write, so the window keeps
/// responding however large the font is.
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
    /// Start `work` off the main thread; it may report its progress.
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

    /// How far the work got: done of total (0 of 0 when it cannot say).
    fn progress(&self) -> (usize, usize) {
        (
            self.progress.0.load(std::sync::atomic::Ordering::Relaxed),
            self.progress.1.load(std::sync::atomic::Ordering::Relaxed),
        )
    }
}

/// What a run of `render rows` for the Compare Text window came back with:
/// the reply, the picture that it wrote, and how many of its pixels make a
/// point on this screen.
#[derive(Debug)]
struct ComparedText {
    run: loveletter_format::TextRowsRun,
    picture: PathBuf,
    scale: f64,
}

/// What a run of the Blind Reading sheet came back with: the sheets that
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
    /// Called off, or the work ended without an answer.
    Stopped,
    /// The work ended after this window opened another font: whatever it
    /// wrote went to the font that it started on, named here, and nothing of
    /// it is taken into the font that the window shows now.
    Elsewhere(std::path::PathBuf),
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

/// A font as a status line names it: the file's name without its
/// extension (`SeaOfLove`), or the whole path when it has none.
fn font_label(font: &std::path::Path) -> String {
    font.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| font.display().to_string())
}

/// What an action does once its edit is in, or refused.
type AfterEdit = Box<dyn FnOnce(&Delegate)>;

/// An edit of this window that found the font held by another process (an
/// agent in the middle of a save). A session of its own writes the edit off
/// the main thread and waits until the hold ends, as an agent's command
/// would. Meanwhile the window keeps responding, and its status line reports
/// that the font is held. The struct also keeps what the action does once the
/// edit is in (see [`Delegate::edit`]).
struct LaterEdit {
    /// The write, until it starts. Edits start one at a time, in the order
    /// that they were made, each on a session of its own.
    write: Option<Box<dyn FnOnce() -> Option<Landed> + Send>>,
    task: Option<loveletter_font::BackgroundTask<Option<Landed>>>,
    /// The written edit, until this window takes it in, and how many ticks
    /// the window has waited for that.
    landed: Option<Landed>,
    waited: u8,
    /// What the action does once the edit is in, or refused.
    then: Option<AfterEdit>,
    /// Whether the status line reports that the font is held while this
    /// edit waits. It does for an edit that found the font held. It does not
    /// for work that always writes off the main thread under its own sheet.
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
/// history stands now, what the edit carried to the family's other styles,
/// and what it kerned again. The window has taken the edit in once its own
/// position in the history reaches `cursor`.
#[derive(Debug)]
struct Landed {
    cursor: u64,
    carry: Vec<loveletter_format::StyleCarry>,
    only: bool,
    rekerned: usize,
    kerning_waited: bool,
}

/// How many ticks the window waits for an edit written off the main thread
/// before it goes on without having seen it: ten seconds.
const LANDING_LOOKS: u8 = 20;

/// Whether the font that `session` edits is free to edit now: nobody holds
/// it (an agent in the middle of a save does, for the moment of its write).
/// The probe takes the lock without waiting and releases it at once.
fn font_is_free(session: &FamilySession) -> bool {
    loveletter_font::hold_against_edits(session.store().root()).is_some()
}

/// What a join reports besides its op: how many letters join, and which
/// letters stay apart and why.
type JoinExtra = loveletter_format::JoinedLetters;

/// Join Letters running off the main thread: the work, whether it joins the
/// letters (`true`) or sets them apart, the other styles that it reaches,
/// and whether it is writing yet.
#[derive(Debug)]
struct JoinTask {
    task: loveletter_font::CommittingTask<
        loveletter_font::Result<Option<loveletter_format::WorkedOut<JoinExtra>>>,
    >,
    on: bool,
    others: Vec<String>,
    /// The written join, until this window takes it in, and how many ticks
    /// the window has waited for that.
    written: Option<loveletter_format::WorkedOut<JoinExtra>>,
    waited: u8,
}

/// A style being added off the main thread: the result is `None` when the
/// person cancelled it.
type AddStyleTask =
    loveletter_font::BackgroundTask<loveletter_font::Result<Option<loveletter_format::AddedStyle>>>;

/// The features the preview has on, in the order they apply, and the
/// language its text is in (for `locl`).
type PreviewFeatures = (Vec<loveletter_font::AlternateFeature>, Option<String>);

/// A finished export: the file, its size against the budget, and the older
/// copies of it that are installed on the system.
type Exported = loveletter_compile::export::Exported;

/// What the delegate owns for the lifetime of the app.
#[derive(Debug, Default)]
pub struct Ivars {
    window: OnceCell<Retained<NSWindow>>,
    status: OnceCell<Retained<NSTextField>>,
    last_change: OnceCell<Retained<NSTextField>>,
    grid: OnceCell<Retained<NSCollectionView>>,
    overview: OnceCell<Retained<GlyphOverview>>,
    preview_text: OnceCell<Retained<NSTextField>>,
    preview: OnceCell<Retained<PreviewView>>,
    /// Replaced when the language changes and the menu bar is rebuilt.
    undo_item: RefCell<Option<Retained<NSMenuItem>>>,
    redo_item: RefCell<Option<Retained<NSMenuItem>>>,
    /// Font > Stop Auto Kern: enabled while the font has a kerning run to
    /// stop — while its kerning follows the shapes and while it waits.
    stop_kern_item: RefCell<Option<Retained<NSMenuItem>>>,
    /// Font > Join Letters: checked while the font's letters join.
    join_item: RefCell<Option<Retained<NSMenuItem>>>,
    /// The sheet that Join Letters shows while it works, and its work.
    join_sheet: RefCell<Option<crate::join_letters::JoinLettersSheet>>,
    join_readiness: RefCell<Option<crate::join_letters::JoinReadinessSheet>>,
    join_task: RefCell<Option<JoinTask>>,
    /// Quit was chosen while long work (Join Letters, Even the Colour, Auto
    /// Kern) was writing. The app quits once the write is done, never halfway
    /// through it. After a Quit from the menu, the app quits again at that
    /// point. After a Quit from elsewhere (the Dock), AppKit waits for the
    /// app's answer.
    quit_after_write: Cell<bool>,
    terminate_later: Cell<bool>,
    /// Font > Natural Variation: checked while the font's letters vary.
    variation_item: RefCell<Option<Retained<NSMenuItem>>>,
    /// Font > Vertical Text: checked while the font is set vertically.
    vertical_text_item: RefCell<Option<Retained<NSMenuItem>>>,
    /// Font > Proportional Advances: checked while the font has them.
    proportional_item: RefCell<Option<Retained<NSMenuItem>>>,
    /// Font > One Pen for Ideographs: checked while the font draws every
    /// ideograph with one pen.
    one_pen_item: RefCell<Option<Retained<NSMenuItem>>>,
    /// Font > Even the Colour: grey while the font draws every ideograph
    /// with one pen.
    even_colour_item: RefCell<Option<Retained<NSMenuItem>>>,
    /// Font > Auto Kern Vertical: offered while the font is set vertically.
    auto_kern_vertical_item: RefCell<Option<Retained<NSMenuItem>>>,
    /// Auto Kern Vertical's work, under the Auto Kern sheet.
    auto_kern_vertical_task:
        RefCell<Option<WriteTask<loveletter_font::vertical_kerning::VerticalKerning>>>,
    /// The sheet that Natural Variation shows while it draws, and its work.
    variation_sheet: RefCell<Option<crate::natural_variation::VariationSheet>>,
    variation_task: RefCell<Option<VariationTask>>,
    /// The sheet that Even the Colour shows while it works out its shares,
    /// and its work.
    even_sheet: RefCell<Option<crate::even_colour::EvenColourSheet>>,
    even_task: RefCell<Option<WriteTask<loveletter_font::EvenChange>>>,
    /// The sheet that Balance the Set shows while it works, and the work.
    balance_sheet: RefCell<Option<crate::even_colour::EvenColourSheet>>,
    balance_task: RefCell<Option<WriteTask<loveletter_font::han_balance::BalanceChange>>>,
    compose_stale_sheet: RefCell<Option<crate::even_colour::EvenColourSheet>>,
    /// The Blind Reading sheet while it is up, its run, whether that run
    /// scores (else it writes sheets), and the folder that the sheets went
    /// into last, which the sheet starts with next time.
    reading: RefCell<Option<crate::reading::ReadingSheet>>,
    reading_task: RefCell<Option<WriteTask<ReadingDone>>>,
    reading_scores: Cell<bool>,
    reading_folder: RefCell<Option<PathBuf>>,
    /// While Read Sheets runs: the flag that stops it, and the folder read
    /// with its number of sheets, for the progress line.
    reading_stop: RefCell<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>>,
    reading_progress: RefCell<Option<(PathBuf, usize)>>,
    compose_stale_task: RefCell<Option<WriteTask<loveletter_font::han_compose::ComposedAgain>>>,
    /// **Fix** in the Check sheet: `font review --fix` run through the
    /// loveletter command, and what it ran.
    fix_task: RefCell<Option<WriteTask<loveletter_format::FixRun>>>,
    /// **Release Check** in the Check sheet: `font release-check` run
    /// through the loveletter command, and what the gate found.
    release_task: RefCell<Option<WriteTask<loveletter_format::ReleaseRun>>>,
    /// The gate's findings as rows at the top of the Check sheet's list,
    /// until the font changes.
    release_rows: RefCell<Vec<loveletter_font::CheckRow>>,
    /// The rows that the check last gave, so the gate's rows can join them.
    check_rows: RefCell<Vec<loveletter_font::CheckRow>>,
    /// Font > Compare Characters…: its sheet while it is up, and `font
    /// compare` run through the loveletter command.
    compare_chars: RefCell<Option<CompareCharsSheet>>,
    compare_chars_task: RefCell<Option<WriteTask<loveletter_format::CompareRun>>>,
    /// Font > Compare Text…: its window, kept once built so that it opens
    /// again with its rows, and `render rows` run through the loveletter
    /// command with the picture that it writes and what it was asked.
    compare_text: RefCell<Option<CompareTextWindow>>,
    compare_text_task: RefCell<Option<WriteTask<ComparedText>>>,
    /// Set when the rows must be set again once the run under way ends.
    compare_text_again: Cell<bool>,
    /// How many pictures the window has asked for, which names the next.
    compare_text_pictures: Cell<u64>,
    /// Font > Compose Han…: its sheet while it is up, and the composing work
    /// that runs off the main thread once Compose is pressed.
    compose_han_sheet: RefCell<Option<crate::compose_han::ComposeHanSheet>>,
    compose_han_task: RefCell<Option<WriteTask<loveletter_font::han_missing::HanComposed>>>,
    /// The sheet that Auto Kern shows while it works out the pairs, and its work.
    auto_kern_sheet: RefCell<Option<crate::auto_kern::AutoKernSheet>>,
    auto_kern_task: RefCell<Option<WriteTask<loveletter_format::Kerned>>>,
    /// Which long work the menus last asked about (see
    /// [`Delegate::menus_follow_work`]).
    work_in_menus: Cell<u8>,
    /// The changes that Undo and Redo name right now. Pressing one undoes or
    /// redoes exactly that change, never a newer one that it did not show.
    undo_target: std::cell::Cell<Option<u64>>,
    redo_target: std::cell::Cell<Option<u64>>,
    recent_menu: RefCell<Option<Retained<NSMenu>>>,
    /// The Window menu, set as the application's windows menu once the main
    /// window exists (see `build_main_window`).
    window_menu: RefCell<Option<Retained<NSMenu>>>,
    /// The main window's Edit button, whose caption changes with the language.
    edit_button: OnceCell<Retained<NSButton>>,
    /// The Settings window while it is up.
    settings: RefCell<Option<crate::settings::SettingsWindow>>,
    /// The text the preview was last laid out from.
    previewed_text: RefCell<String>,
    /// A timer that fires every half second: it catches text set from outside the field editor.
    timer: OnceCell<Retained<NSTimer>>,
    session: RefCell<Option<FamilySession>>,
    /// A font that Finder asked to open before the window was built.
    pending_open: RefCell<Option<PathBuf>>,
    /// The "New Font" sheet while it is up.
    new_font: RefCell<Option<NewFontSheet>>,
    /// The "New Glyph" sheet while it is up.
    new_glyph: RefCell<Option<NewGlyphSheet>>,
    /// The "Export" sheet while it is up.
    export: RefCell<Option<ExportSheet>>,
    /// The About window while it is up.
    about: RefCell<Option<AboutWindow>>,
    /// The "Import Letters from a Picture" window while it is up.
    boxes: RefCell<Option<BoxesWindow>>,
    /// A command line job for that window, running off the main thread.
    /// The tick collects its answer, and Cancel asks it to stop.
    boxes_job:
        RefCell<Option<loveletter_font::BackgroundTask<std::result::Result<String, String>>>>,
    /// A build running on a background thread; the tick collects its result.
    export_pending: RefCell<Option<std::sync::mpsc::Receiver<loveletter_font::Result<Exported>>>>,
    /// The "Release for the Web" sheet while it is up, with the release
    /// that it runs.
    release_web: RefCell<Option<crate::release_web::ReleaseWebSheet>>,
    /// The "Export Web Specimen" sheet while it is up.
    web_specimen: RefCell<Option<WebSpecimenSheet>>,
    /// A web specimen being written on a background thread; the tick
    /// collects it.
    web_specimen_pending: RefCell<
        Option<
            std::sync::mpsc::Receiver<
                loveletter_font::Result<loveletter_compile::web_specimen::Specimen>,
            >,
        >,
    >,
    /// The "Masters" sheet while it is up.
    masters: RefCell<Option<MastersSheet>>,
    /// The "Compare With" sheet while it is up.
    compare: RefCell<Option<CompareSheet>>,
    /// The "Check" sheet while it is up.
    check: RefCell<Option<CheckSheet>>,
    /// The Join Check… sheet while it is up.
    join_check: RefCell<Option<JoinCheckSheet>>,
    hint_check: RefCell<Option<HintCheckSheet>>,
    /// The Pen Advice… sheet while it is up.
    pen_advice: RefCell<Option<crate::pen_advice::PenAdviceSheet>>,
    /// The pen that Pen Advice's Apply is writing off the main thread.
    pen_task: RefCell<Option<WriteTask<loveletter_format::Rekerned>>>,
    /// The Rebuild… sheet while it is up.
    rebuild: RefCell<Option<crate::rebuild::RebuildSheet>>,
    /// The "Notes" sheet while it is up.
    notes: RefCell<Option<NotesSheet>>,
    /// Edit > History…, while it is up.
    history: RefCell<Option<HistorySheet>>,
    /// The part of the preview's text that was selected when Notes opened:
    /// a note may be about just that run.
    preview_selection: RefCell<Option<String>>,
    /// The Check sheet's rows being worked out off the main thread; the
    /// tick collects them.
    check_job: RefCell<loveletter_font::CheckJob>,
    /// The Proof… sheet while it is up, and its proofs being drawn off the
    /// main thread; the tick collects them.
    proof: RefCell<Option<ProofSheet>>,
    proof_job: RefCell<loveletter_render::ProofJob>,
    /// Whether the font is done, shown on the status row: the first line of `font score`.
    score_label: OnceCell<Retained<NSTextField>>,
    /// A score being worked out on a background thread; the tick collects it.
    score_pending:
        RefCell<Option<std::sync::mpsc::Receiver<loveletter_font::Result<loveletter_font::Score>>>>,
    /// The font changed while a score was running: score again when it lands.
    score_dirty: std::cell::Cell<bool>,
    /// The latest score, so that the briefing ends with it as the CLI's briefing does.
    last_score: RefCell<Option<loveletter_font::Score>>,
    /// The "Metrics" sheet while it is up.
    metrics: RefCell<Option<MetricsSheet>>,
    /// The Names and Licence sheet while it is up.
    rename: RefCell<Option<RenameSheet>>,
    /// The "Add Style" sheet while it is up.
    add_style: RefCell<Option<crate::add_style::AddStyleSheet>>,
    /// The "Compose Ligatures" sheet while it is up.
    compose: RefCell<Option<ComposeSheet>>,
    /// The "Copy From Font" sheet while it is up.
    copy: RefCell<Option<CopySheet>>,
    /// The "Import Font" sheet while it is up.
    import_sheet: RefCell<Option<ImportSheet>>,
    /// The "Kerning Voice" sheet while it is up.
    voice_sheet: RefCell<Option<VoiceSheet>>,
    /// The Kerning Check while its sheet is up: it reads the font again
    /// whenever the font changes, whoever changed it.
    kerning_check: RefCell<Option<KerningCheckSitting>>,
    /// An import running off the main thread; the tick collects it.
    import_task: RefCell<
        Option<
            loveletter_font::BackgroundTask<
                loveletter_font::Result<Option<loveletter_compile::ImportedTo>>,
            >,
        >,
    >,
    /// A style being added (and drawn at its weight) off the main thread,
    /// with the family that it goes into; the tick collects it.
    add_style_task: RefCell<Option<(PathBuf, AddStyleTask)>>,
    /// A voice fit running off the main thread; the tick collects it.
    voice_task: RefCell<
        Option<loveletter_font::BackgroundTask<loveletter_font::Result<loveletter_font::VoiceFit>>>,
    >,
    /// The "Monospace" sheet while it is up.
    monospace: RefCell<Option<MonospaceSheet>>,
    /// The "Overshoot and Ink Traps" sheet while it is up.
    overshoot: RefCell<Option<OvershootSheet>>,
    /// The "Add Glyphs from Template" sheet while it is up.
    add_template: RefCell<Option<AddTemplateSheet>>,
    /// The "Advance" sheet while it is up.
    advance: RefCell<Option<AdvanceSheet>>,
    /// Font › More Commands…: the command sheet while it is up.
    command_sheet: RefCell<Option<std::rc::Rc<crate::command_sheet::CommandSheet>>>,
    /// The "Aperture" sheet while it is up.
    aperture: RefCell<Option<ApertureSheet>>,
    /// The "Marks" sheet while it is up.
    marks: RefCell<Option<crate::marks::MarksSheet>>,
    /// Font > Kerning Groups…, while it is up.
    groups: RefCell<Option<crate::groups::GroupsSheet>>,
    /// Font > Kerning Pairs…, while it is up.
    pairs: RefCell<Option<crate::kerning_pairs::PairsSheet>>,
    /// Font > Reference Fonts…, while it is up.
    references: RefCell<Option<crate::references::ReferencesSheet>>,
    /// Set when the Reference Fonts sheet closes: it stops the reading that
    /// runs for the sheet.
    references_stop: RefCell<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The reading of the reference fonts, off the main thread.
    references_pending: RefCell<
        Option<
            std::sync::mpsc::Receiver<
                loveletter_font::Result<loveletter_compile::kern_reference::ReferenceSet>,
            >,
        >,
    >,
    /// The median voice of the last reading, which Use Their Voice keeps.
    references_voice: RefCell<Option<loveletter_font::Voice>>,
    /// How many references voted on it.
    references_voting: Cell<usize>,
    /// The "Marks in Glyph" sheet while it is up, and the glyph that it is for.
    placements: RefCell<Option<(crate::placements::PlacementsSheet, String)>>,
    /// The "Parts in Glyph" sheet while it is up, and the glyph that it is for.
    parts: RefCell<Option<(crate::parts::PartsSheet, String)>>,
    /// The "Compose from Structure" sheet while it is up, and the glyph that
    /// it is for.
    structure: RefCell<Option<(crate::compose_structure::StructureSheet, String)>>,
    /// The "Sidebearings" sheet while it is up.
    sidebearings: RefCell<Option<SidebearingsSheet>>,
    /// The "Transform" sheet while it is up.
    transform: RefCell<Option<TransformSheet>>,
    /// The "Unicode" sheet while it is up.
    unicodes: RefCell<Option<UnicodesSheet>>,
    /// The "Anchors" sheet while it is up.
    anchors: RefCell<Option<AnchorsSheet>>,
    /// The "Shaping" sheet while it is up.
    shaping: RefCell<Option<ShapingSheet>>,
    /// The "Reordering" sheet while it is up.
    reordering: RefCell<Option<ReorderingSheet>>,
    /// The "Make Alternate" sheet while it is up.
    alternate: RefCell<Option<crate::alternate::AlternateSheet>>,
    /// The preview's Features button, and its popover while it is open.
    features_button: OnceCell<Retained<NSButton>>,
    features_popover: RefCell<Option<Retained<objc2_app_kit::NSPopover>>>,
    /// The click that last closed the Features popover from outside it.
    features_closed_by: Cell<Option<NSInteger>>,
    /// The Vertical box beside the Features button: the preview is a
    /// column, top to bottom, while it is on.
    preview_vertical: OnceCell<Retained<NSButton>>,
    /// A label under the preview while it shows a column: how many of the
    /// column's pairs the vertical kerning moved.
    preview_vertical_pairs: OnceCell<Retained<NSTextField>>,
    /// Where the preview stands: a strip for a line, a pane at the window's
    /// right edge for a column.
    preview_place: OnceCell<crate::preview_place::PreviewPlace>,
    /// The features the preview has on and the language its text is in,
    /// per open font (its file), for as long as the app runs.
    preview_features: RefCell<std::collections::HashMap<PathBuf, PreviewFeatures>>,
    /// The "Add Standard Features" sheet while it is up.
    add_features: RefCell<Option<crate::add_features::AddFeaturesSheet>>,
    /// The "Set Kern Pair" sheet while it is up.
    kern: RefCell<Option<KernSetSheet>>,
    /// The "Spacing & Kerning" sheet while it is up.
    spacing: RefCell<Option<crate::spacing::SpacingSheet>>,
    /// The axis sliders beside the preview, when the font has axes.
    axis_sliders: OnceCell<Retained<crate::preview::AxisSliders>>,
    /// Which master the preview draws with.
    preview_master: OnceCell<Retained<objc2_app_kit::NSPopUpButton>>,
    /// Which style of the family is open.
    style_popup: OnceCell<Retained<objc2_app_kit::NSPopUpButton>>,
    /// The "This style only" box beside the switcher sets the scope that every
    /// edit follows, and the editor's checkbox shares it. The caption shows while it is on.
    style_only: OnceCell<Retained<NSButton>>,
    edit_scope: OnceCell<Retained<NSTextField>>,
    /// The glyph editor window, once opened.
    editor: RefCell<Option<EditorWindow>>,
    /// The main window's "glyph to edit" field.
    editor_field: OnceCell<Retained<NSTextField>>,
    /// The glyphs in the order that the grid shows them, for click-to-select.
    cells: RefCell<Vec<CellContent>>,
    /// The folder that the last font was created in; it is proposed next time.
    last_folder: RefCell<Option<PathBuf>>,
    /// Edits of this window that found the font held by another process.
    /// They are written off the main thread one at a time, in the order that
    /// they were made (see `Delegate::edit`).
    later_edits: RefCell<std::collections::VecDeque<LaterEdit>>,
    /// What the status line showed before it reported that the font is held.
    /// The "Sample Page Phrases" sheet while it is up.
    sample_phrases: RefCell<Option<SamplePhrasesSheet>>,
    /// The sample pages that File › Print Sample Page… draws off the main
    /// thread; the tick collects them and opens the print dialog.
    print_pending: RefCell<
        Option<std::sync::mpsc::Receiver<loveletter_font::Result<crate::print_sample::Prepared>>>,
    >,
    /// The print dialog's Sample Page part while the dialog is up.
    printing: RefCell<Option<Retained<crate::print_sample::SampleAccessory>>>,
    /// What the printer that took the sample pages reports, read off the
    /// main thread; the tick says it on the status line.
    printer_check: RefCell<
        Option<(
            String,
            std::sync::mpsc::Receiver<Option<loveletter_render::PrinterState>>,
        )>,
    >,
    status_before_wait: RefCell<Option<String>>,
    /// What the edit being taken in from off the main thread right now kerned
    /// again. `show_rekern` reports it as it reports an edit made in place.
    landed_rekern: Cell<Option<(usize, bool)>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Delegate` has no Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Delegate;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: NSWindowDelegate's methods are all optional and have no safety
    // requirements; the delegate answers the resize and move of the main
    // window, to keep its frame.
    unsafe impl NSWindowDelegate for Delegate {}

    // SAFETY: NSApplicationDelegate has no safety requirements.
    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            let mtm = self.mtm();
            let app = NSApplication::sharedApplication(mtm);

            loveletter_ui_text::set_language(language_in_effect());
            self.install_menus();
            accept_only_driver_keys_under_test();
            accept_driver_drags_under_test();
            self.catch_up_before_input();
            install_app_icon(&app);
            self.build_main_window(mtm);
            // The Window menu lists the app's windows only once it is the
            // application's windows menu, and only once there is a window to
            // list: set at launch, before the window, it kept the window out
            // of the accessibility tree (backlog item 250).
            if let Some(menu) = self.ivars().window_menu.borrow().as_ref() {
                app.setWindowsMenu(Some(menu));
            }
            self.rebuild_recent_menu();
            self.open_font_from_args();
            if let Some(path) = self.ivars().pending_open.borrow_mut().take() {
                self.open_from_finder(&path);
            }
            // SAFETY: `tick:` is implemented below; the delegate outlives the timer.
            let timer = unsafe {
                NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                    0.5,
                    self,
                    sel!(tick:),
                    None,
                    true,
                )
            };
            let _ = self.ivars().timer.set(timer);

            // Under a blackbox test the app is an accessory: it has no Dock icon
            // and never owns the menu bar, so a run leaves the screen as the
            // person arranged it. Its menus still exist for the driver to press.
            app.setActivationPolicy(if std::env::var("LOVELETTER_UI_TEST").is_ok() {
                NSApplicationActivationPolicy::Accessory
            } else {
                NSApplicationActivationPolicy::Regular
            });
            // A blackbox test activates cooperatively so the app stays in the
            // accessibility tree without stealing the keyboard.
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(std::env::var("LOVELETTER_UI_TEST").is_err());
            // Launching a windowed app brings it forward whatever it asks for.
            // A driver needs no focus: it presses through the accessibility API
            // and posts keys to the process. So under a test the app hands the
            // keyboard straight back, and the person typing never loses a letter
            // to a window that they cannot even see.
            if std::env::var("LOVELETTER_UI_TEST").is_ok() {
                app.deactivate();
            }
        }

        /// Finder, the Dock icon or Open With hands the app a font. The app
        /// shows one font at a time, so it opens the first one.
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _app: &NSApplication, urls: &NSArray<NSURL>) {
            let Some(path) = urls
                .iter()
                .find_map(|url| url.path().map(|p| PathBuf::from(p.to_string())))
            else {
                return;
            };
            if self.ivars().window.get().is_none() {
                *self.ivars().pending_open.borrow_mut() = Some(path);
                return;
            }
            self.open_from_finder(&path);
        }

        /// Join Letters, once past its point of no return, finishes writing
        /// before the app quits. The sheet reports this, and the app quits right after.
        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(
            &self,
            _sender: &NSApplication,
        ) -> objc2_app_kit::NSApplicationTerminateReply {
            if self.writing_now() {
                self.ivars().terminate_later.set(true);
                objc2_app_kit::NSApplicationTerminateReply::TerminateLater
            } else {
                objc2_app_kit::NSApplicationTerminateReply::TerminateNow
            }
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn should_terminate_after_last_window_closed(&self, _sender: &NSApplication) -> bool {
            true
        }

        /// Quit leaves no work behind: it ends Join Check's text recognisers,
        /// the heaviest work that the app runs in the background.
        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            // A frame noted just before Quit is written now.
            self.keep_noted_window_frame(true);
            if let Some(sheet) = self.ivars().join_check.borrow().as_ref() {
                sheet.cancel_legibility();
            }
            if let Some(editor) = self.ivars().editor.borrow().as_ref() {
                editor.cancel_legibility();
            }
            if let Some(join) = self.ivars().join_task.borrow().as_ref() {
                join.task.cancel();
            }
            if let Some(even) = self.ivars().even_task.borrow().as_ref() {
                even.task.cancel();
            }
            if let Some(balance) = self.ivars().balance_task.borrow().as_ref() {
                balance.task.cancel();
            }
            if let Some(stale) = self.ivars().compose_stale_task.borrow().as_ref() {
                stale.task.cancel();
            }
            if let Some(han) = self.ivars().compose_han_task.borrow().as_ref() {
                han.task.cancel();
            }
            if let Some(kern) = self.ivars().auto_kern_task.borrow().as_ref() {
                kern.task.cancel();
            }
            if let Some(kern) = self.ivars().auto_kern_vertical_task.borrow().as_ref() {
                kern.task.cancel();
            }
            if let Some(pen) = self.ivars().pen_task.borrow().as_ref() {
                pen.task.cancel();
            }
            if let Some(sheet) = self.ivars().pen_advice.borrow().as_ref() {
                sheet.cancel();
            }
            if let Some(sheet) = self.ivars().rebuild.borrow().as_ref() {
                sheet.stop();
            }
        }
    }

    // SAFETY: NSControlTextEditingDelegate has no safety requirements.
    unsafe impl NSControlTextEditingDelegate for Delegate {
        #[unsafe(method(controlTextDidChange:))]
        fn control_text_did_change(&self, _notification: &NSNotification) {
            // The fields that report typing: the preview's text and,
            // while their sheet is over the window, the Kerning Check's
            // number and the Voice sheet's numbers, the base of the
            // Make Alternate sheet, the Set Kern Pair sheet's pair, and
            // the fields of the command sheet.
            if self.ivars().kern.borrow().is_some() {
                self.follow_kern_sheet();
            } else if self.ivars().alternate.borrow().is_some() {
                self.follow_alternate_sheet();
            } else if self.ivars().kerning_check.borrow().is_some() {
                self.draw_kerning_check();
            } else if self.ivars().voice_sheet.borrow().is_some() {
                self.follow_voice_fields();
            } else if let Some(sheet) = self.ivars().command_sheet.borrow().clone() {
                sheet.follow_fields();
            } else {
                self.update_preview();
            }
        }
    }

    // SAFETY: NSTextFieldDelegate has no safety requirements.
    unsafe impl NSTextFieldDelegate for Delegate {}

    // SAFETY: NSPopoverDelegate has no safety requirements.
    unsafe impl NSPopoverDelegate for Delegate {
        /// The Features popover closed: remember the click that closed it,
        /// so that the Features button's own press for that click leaves it shut.
        #[unsafe(method(popoverDidClose:))]
        fn popover_did_close(&self, _notification: &NSNotification) {
            self.ivars().features_closed_by.set(click_number(self.mtm()));
        }
    }

    // SAFETY: NSMenuItemValidation has no safety requirements.
    unsafe impl NSMenuItemValidation for Delegate {
        /// AppKit asks before it shows a menu whose items it enables by
        /// itself. Stop Auto Kern is offered only while the font has a kerning
        /// run to stop; every other item of ours is offered as before.
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            // Show Neighbours acts on the open editor: it is ticked while the editor
            // sets the glyph between its neighbours, and offered only while one is open.
            if let Some(enabled) = self.validate_edit_item(item) {
                enabled
            } else if item.action() == Some(sel!(toggleNeighbours:)) {
                let shown = self
                    .ivars()
                    .editor
                    .borrow()
                    .as_ref()
                    .map(|e| e.view.neighbours_shown());
                item.setState(if shown == Some(true) {
                    objc2_app_kit::NSControlStateValueOn
                } else {
                    objc2_app_kit::NSControlStateValueOff
                });
                shown.is_some()
            } else if item.action() == Some(sel!(toggleOutlinePoints:)) {
                // Ticked while the editor shows the outline's points, and
                // offered while it shows a glyph that strokes draw.
                let shown = self
                    .ivars()
                    .editor
                    .borrow()
                    .as_ref()
                    .filter(|e| e.window.isVisible())
                    .map(|e| (e.view.outline_points_shown(), e.view.outline_points_offered()));
                item.setState(if shown.is_some_and(|(on, _)| on) {
                    objc2_app_kit::NSControlStateValueOn
                } else {
                    objc2_app_kit::NSControlStateValueOff
                });
                shown.is_some_and(|(_, offered)| offered)
            } else if item.action() == Some(sel!(clearOutlineCorrections:)) {
                // Only a glyph with corrections has any to clear.
                self.field_has_corrections()
            } else if item.action() == Some(sel!(absorbOutlineOverrides:)) {
                // Only a glyph with corrections has any to take in.
                self.field_has_corrections()
            } else if item.action() == Some(sel!(fitSkeletonToOutline:)) {
                // Only a baked glyph has an outline to fit a skeleton to.
                self.field_is_baked()
            } else if item.action() == Some(sel!(redrawLigature:)) {
                // Only a ligature of letters can be drawn from them again.
                self.field_names_ligature_of_letters()
            } else if item.action() == Some(sel!(drawLeftForm:)) {
                // Only a Han part with no left form yet.
                self.field_offers_left_form()
            } else if item.action() == Some(sel!(drawWideForm:)) {
                // Only a Han part with no form for the top yet.
                self.field_offers_wide_form()
            } else if item.action() == Some(sel!(addFlourish:)) {
                // Only a glyph that takes a flourish that it does not have yet.
                self.field_offers(|font, name| {
                    loveletter_font::flourish::offered_kind(font, name).is_some()
                })
            } else if item.action() == Some(sel!(removeFlourish:)) {
                // Only a glyph that carries a flourish.
                self.field_offers(loveletter_font::flourish::has_flourish)
            } else if item.action() == Some(sel!(joinLetters:)) {
                // One join at a time: the join under way reports this in its sheet.
                self.ivars().join_task.borrow().is_none()
            } else if item.action() == Some(sel!(evenColour:)) {
                // Levelling the colour would undo the choice of one pen.
                self.update_one_pen_items();
                self.ivars().even_task.borrow().is_none() && !self.font_draws_one_pen()
            } else if item.action() == Some(sel!(evenLetters:)) {
                self.ivars().session.try_borrow().is_ok_and(|g| g.is_some())
            } else if item.action() == Some(sel!(onePen:)) {
                self.update_one_pen_items();
                self.ivars().even_task.borrow().is_none()
                    && self.ivars().session.try_borrow().is_ok_and(|g| g.is_some())
            } else if item.action() == Some(sel!(balanceSet:)) {
                self.ivars().balance_task.borrow().is_none()
            } else if item.action() == Some(sel!(composeStale:)) {
                // One layout at a time: the one under way reports this in its sheet.
                self.ivars().compose_stale_task.borrow().is_none()
            } else if item.action() == Some(sel!(showComposeHan:)) {
                // One composing at a time: the one under way reports this in its sheet.
                self.ivars().compose_han_task.borrow().is_none()
            } else if item.action() == Some(sel!(autoKern:))
                || item.action() == Some(sel!(autoKernWords:))
            {
                // One kerning at a time: the one under way reports this in its sheet.
                self.kerning_idle()
            } else if item.action() == Some(sel!(autoKernVertical:)) {
                // Only a column kerns these pairs: the item explains why it
                // is grey while the font is not set vertically.
                self.update_vertical_items();
                self.kerning_idle() && self.font_is_vertical()
            } else if item.action() == Some(sel!(verticalText:))
                || item.action() == Some(sel!(proportionalAdvances:))
            {
                self.update_vertical_items();
                self.ivars().session.try_borrow().is_ok_and(|g| g.is_some())
            } else {
                item.action() != Some(sel!(stopAutoKern:)) || self.kerning_can_stop()
            }
        }
    }

    // SAFETY: NSCollectionViewDelegate has no safety requirements.
    unsafe impl NSCollectionViewDelegate for Delegate {
        #[unsafe(method(collectionView:didSelectItemsAtIndexPaths:))]
        fn did_select_items(
            &self,
            _view: &NSCollectionView,
            index_paths: &NSSet<NSIndexPath>,
        ) {
            let Some(path) = index_paths.anyObject().and_then(|p| p.downcast::<NSIndexPath>().ok())
            else {
                return;
            };
            let index = path.item();
            if let Some(name) = self
                .ivars()
                .cells
                .borrow()
                .get(usize::try_from(index).unwrap_or(usize::MAX))
                .map(|c| c.name.clone())
            {
                self.select_glyph(&name);
            }
        }
    }

    // Menu and sheet actions. The File menu item has no target, so the
    // responder chain ends here. The sheet's buttons target the delegate directly.
    impl Delegate {
        #[unsafe(method(tick:))]
        fn tick(&self, _timer: &NSTimer) {
            // A test's app hands the keyboard straight back. Launching a
            // windowed app brings it forward whatever it asks for, and the
            // driver needs no focus: it presses through the accessibility API
            // and posts keys to the process. So the app gives up activation
            // again on every tick rather than once at launch. A person who is
            // typing then never loses a letter to a window that they cannot see.
            hand_back_focus_under_test(self.mtm());
            self.on_tick();
        }

        #[unsafe(method(newFont:))]
        fn new_font_action(&self, _sender: Option<&AnyObject>) {
            self.show_new_font_sheet();
        }

        #[unsafe(method(showSettings:))]
        fn show_settings_action(&self, _sender: Option<&AnyObject>) {
            let mtm = self.mtm();
            if self.ivars().settings.borrow().is_none() {
                let settings = crate::settings::SettingsWindow::new(mtm, self);
                settings.window.center();
                *self.ivars().settings.borrow_mut() = Some(settings);
            }
            if let Some(settings) = self.ivars().settings.borrow().as_ref() {
                give_keyboard(&settings.window);
                hand_back_focus_under_test(self.mtm());
            }
        }

        #[unsafe(method(chooseLanguage:))]
        fn choose_language_action(&self, _sender: Option<&AnyObject>) {
            let chosen = self
                .ivars()
                .settings
                .borrow()
                .as_ref()
                .map(|w| w.chosen());
            if let Some(chosen) = chosen {
                match Settings::update(|s| s.language = chosen) {
                    Ok(_) => self.follow_language(),
                    Err(e) => self.set_status(&plain_error(tr!("Could not save the settings"), &e)),
                }
            }
        }

        #[unsafe(method(showAbout:))]
        fn show_about_action(&self, _sender: Option<&AnyObject>) {
            let mtm = self.mtm();
            if self.ivars().about.borrow().is_none() {
                let about = AboutWindow::new(mtm, self, env!("CARGO_PKG_VERSION"));
                about.window.center();
                *self.ivars().about.borrow_mut() = Some(about);
            }
            if let Some(about) = self.ivars().about.borrow().as_ref() {
                give_keyboard(&about.window);
                hand_back_focus_under_test(self.mtm());
            }
        }

        #[unsafe(method(closeAbout:))]
        fn close_about_action(&self, _sender: Option<&AnyObject>) {
            if let Some(about) = self.ivars().about.borrow_mut().take() {
                about.window.close();
            }
        }

        /// The link in About: open the repository in the person's web
        /// browser. Only this press opens it.
        #[unsafe(method(openRepository:))]
        fn open_repository_action(&self, _sender: Option<&AnyObject>) {
            if let Some(url) = NSURL::URLWithString(&NSString::from_str(ids::APP_REPOSITORY)) {
                objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        #[unsafe(method(importLetters:))]
        fn import_letters_action(&self, _sender: Option<&AnyObject>) {
            self.show_boxes_window();
        }

        #[unsafe(method(chooseBoxesPicture:))]
        fn choose_boxes_picture_action(&self, _sender: Option<&AnyObject>) {
            // A path typed in the field takes priority: that is how a test drives
            // this sheet, and how a person pastes a path that they already have.
            let typed = self
                .ivars()
                .boxes
                .borrow()
                .as_ref()
                .and_then(|w| w.typed_picture());
            if let Some(path) = typed {
                let window = self.ivars().boxes.borrow();
                if let Some(window) = window.as_ref()
                    && let Err(why) = window.open_picture(&path)
                {
                    window.say(&why);
                }
                return;
            }
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setCanChooseFiles(true);
            panel.setCanChooseDirectories(false);
            panel.setPrompt(Some(&NSString::from_str(tr!("Open"))));
            panel.setMessage(Some(&NSString::from_str(tr!("Choose a picture of letters"))));
            if panel.runModal() == NSModalResponseOK
                && let Some(path) = panel.URL().and_then(|url| url.path())
            {
                let path = std::path::PathBuf::from(path.to_string());
                let window = self.ivars().boxes.borrow();
                if let Some(window) = window.as_ref() {
                    window.show_picture_path(&path);
                    if let Err(why) = window.open_picture(&path) {
                        window.say(&why);
                    }
                }
            }
        }

        #[unsafe(method(showBoxesInk:))]
        fn show_boxes_ink_action(&self, _sender: Option<&AnyObject>) {
            let (wants, picture) = {
                let window = self.ivars().boxes.borrow();
                let Some(window) = window.as_ref() else {
                    return;
                };
                (
                    window.wants_ink(),
                    window.canvas.picture_path().map(std::path::PathBuf::from),
                )
            };
            let Some(picture) = picture else {
                if let Some(window) = self.ivars().boxes.borrow().as_ref() {
                    window.follow_ink();
                }
                self.say_boxes(tr!("Open a picture first."));
                return;
            };
            if !wants {
                if let Some(window) = self.ivars().boxes.borrow().as_ref() {
                    window.follow_ink();
                }
                return;
            }
            let Some(place) = self.boxes_place() else {
                self.say_boxes(tr!("Open a font first."));
                return;
            };
            // `boxes ink`, off the main thread; the tick shows the ink when
            // it is written.
            let out = loveletter_ui_ids::boxes::ink_file(&picture);
            self.start_boxes_job(tr!("Lifting the ink\u{2026}"), move |cancelled| {
                loveletter_ui_ids::boxes::write_ink(
                    &|args| run_boxes_command(&place, args, cancelled),
                    &picture,
                    &out,
                )
            });
        }

        #[unsafe(method(proposeBoxes:))]
        fn propose_boxes_action(&self, _sender: Option<&AnyObject>) {
            let Some(picture) = self
                .ivars()
                .boxes
                .borrow()
                .as_ref()
                .and_then(|w| w.canvas.picture_path())
                .map(std::path::PathBuf::from)
            else {
                self.say_boxes(tr!("Open a picture first."));
                return;
            };
            let Some(place) = self.boxes_place() else {
                self.say_boxes(tr!("Open a font first."));
                return;
            };
            let file = picture.with_extension("boxes.json");
            let letters = self
                .ivars()
                .boxes
                .borrow()
                .as_ref()
                .map(|w| w.typed_letters())
                .unwrap_or_default();
            // The reader's boxes, or the ink's own boxes when the reader falls
            // short or the person named the sheet. `propose_boxes` decides,
            // and its reply reports which boxes it chose.
            self.start_boxes_job(tr!("Reading the letters\u{2026}"), move |cancelled| {
                propose_boxes(
                    &|args| run_boxes_command(&place, args, cancelled),
                    &picture,
                    &letters,
                    &file,
                    cancelled,
                )
            });
        }

        #[unsafe(method(mergeBoxes:))]
        fn merge_boxes_action(&self, _sender: Option<&AnyObject>) {
            let window = self.ivars().boxes.borrow();
            let Some(window) = window.as_ref() else {
                return;
            };
            window.take_letter();
            match window.canvas.merge_selected() {
                Ok(message) | Err(message) => window.say(&message),
            }
            window.show_letter();
        }

        #[unsafe(method(deleteBoxes:))]
        fn delete_boxes_action(&self, _sender: Option<&AnyObject>) {
            let window = self.ivars().boxes.borrow();
            let Some(window) = window.as_ref() else {
                return;
            };
            match window.canvas.delete_selected() {
                Ok(message) | Err(message) => window.say(&message),
            }
            window.show_letter();
        }

        #[unsafe(method(takeBoxLetter:))]
        fn take_box_letter_action(&self, _sender: Option<&AnyObject>) {
            // The letter field was left (Return, or a press elsewhere): the
            // box gets its letter now, not only at Import.
            if let Some(window) = self.ivars().boxes.borrow().as_ref() {
                window.take_letter();
            }
        }

        #[unsafe(method(importBoxes:))]
        fn import_boxes_action(&self, _sender: Option<&AnyObject>) {
            let (picture, boxes, file) = {
                let window = self.ivars().boxes.borrow();
                let Some(window) = window.as_ref() else {
                    return;
                };
                // A rename typed just before Import belongs to it.
                window.take_letter();
                let Some(picture) = window.canvas.picture_path().map(std::path::PathBuf::from)
                else {
                    self.say_boxes(tr!("Open a picture first."));
                    return;
                };
                let Some(file) = window.boxes_file() else {
                    self.say_boxes(tr!("Open a picture first."));
                    return;
                };
                (picture, window.canvas.boxes(), file)
            };
            let Some(place) = self.boxes_place() else {
                self.say_boxes(tr!("Open a font first."));
                return;
            };
            if let Err(why) = write_boxes_file(&file, &picture, &boxes) {
                self.say_boxes(&why);
                return;
            }
            self.start_boxes_job(tr!("Importing\u{2026}"), move |cancelled| {
                let args = vec![
                    "font".to_string(),
                    "import-glyphs".to_string(),
                    "--annotations".to_string(),
                    file.display().to_string(),
                ];
                let Some(reply) = run_boxes_command(&place, &args, cancelled)? else {
                    return Ok(ids::font_as_it_was_line());
                };
                let count = reply["imported"].as_array().map_or(0, |a| a.len());
                Ok(trf!("Imported {} letters.", count))
            });
        }

        #[unsafe(method(saveBoxes:))]
        fn save_boxes_action(&self, _sender: Option<&AnyObject>) {
            let window = self.ivars().boxes.borrow();
            let Some(window) = window.as_ref() else {
                return;
            };
            window.take_letter();
            let (Some(picture), Some(file)) = (
                window.canvas.picture_path().map(std::path::PathBuf::from),
                window.boxes_file(),
            ) else {
                window.say(tr!("Open a picture first."));
                return;
            };
            match write_boxes_file(&file, &picture, &window.canvas.boxes()) {
                Ok(()) => window.say(&trf!("Saved {}", file.display())),
                Err(why) => window.say(&why),
            }
        }

        #[unsafe(method(editorTracePicture:))]
        fn editor_trace_picture_action(&self, _sender: Option<&AnyObject>) {
            // The glyph that the editor is showing is the one that the picture is for.
            let name = self
                .ivars()
                .editor
                .borrow()
                .clone()
                .and_then(|editor| editor.view.glyph_name());
            self.show_boxes_window();
            if let Some(window) = self.ivars().boxes.borrow().as_ref() {
                window.set_for_glyph(name.as_deref());
            }
        }

        #[unsafe(method(useBoxesForTracing:))]
        fn use_boxes_for_tracing_action(&self, _sender: Option<&AnyObject>) {
            let (picture, boxed, name) = {
                let window = self.ivars().boxes.borrow();
                let Some(window) = window.as_ref() else {
                    return;
                };
                // A rename typed just before belongs to the box.
                window.take_letter();
                let Some(picture) = window.canvas.picture_path() else {
                    window.say(tr!("Open a picture first."));
                    return;
                };
                let Some(name) = window.target_glyph() else {
                    window.say(
                        "Opened from the editor, this takes the box for that glyph; \
                         Import puts letters into the font instead.",
                    );
                    return;
                };
                let Some(index) = window.canvas.selected() else {
                    window.say(tr!("Press the box you want first."));
                    return;
                };
                let boxes = window.canvas.boxes();
                let Some(boxed) = boxes.get(index).cloned() else {
                    return;
                };
                (picture, boxed, name)
            };
            let Some(place) = self.boxes_place() else {
                self.say_boxes(tr!("Open a font first."));
                return;
            };
            let area = format!("{},{},{},{}", boxed.x, boxed.y, boxed.w, boxed.h);
            self.start_boxes_job(tr!("Working\u{2026}"), move |cancelled| {
                let args = vec![
                    "glyph".to_string(),
                    "hint".to_string(),
                    name.clone(),
                    "--file".to_string(),
                    picture,
                    "--box".to_string(),
                    area,
                ];
                if run_boxes_command(&place, &args, cancelled)?.is_none() {
                    return Ok(ids::font_as_it_was_line());
                }
                Ok(trf!("`{}` now traces from that box.", name))
            });
        }

        #[unsafe(method(cancelBoxesJob:))]
        fn cancel_boxes_job_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_boxes_job();
        }

        #[unsafe(method(closeBoxes:))]
        fn close_boxes_action(&self, _sender: Option<&AnyObject>) {
            // A command that is still running is asked to stop; its answer has
            // nowhere to go.
            if let Some(task) = self.ivars().boxes_job.borrow_mut().take() {
                task.cancel();
            }
            // Dropping the handle alone left the window on the screen.
            if let Some(window) = self.ivars().boxes.borrow_mut().take() {
                window.window.orderOut(None);
            }
        }

        #[unsafe(method(chooseNewFontFolder:))]
        fn choose_new_font_folder_action(&self, _sender: Option<&AnyObject>) {
            self.choose_new_font_folder();
        }

        #[unsafe(method(createNewFont:))]
        fn create_new_font_action(&self, _sender: Option<&AnyObject>) {
            self.create_new_font();
        }

        #[unsafe(method(cancelNewFont:))]
        fn cancel_new_font_action(&self, _sender: Option<&AnyObject>) {
            self.close_new_font_sheet();
        }

        #[unsafe(method(openFont:))]
        fn open_font_action(&self, _sender: Option<&AnyObject>) {
            self.choose_font_to_open();
        }

        #[unsafe(method(openRecent:))]
        fn open_recent_action(&self, sender: Option<&AnyObject>) {
            let Some(item) = sender.and_then(|s| s.downcast_ref::<NSMenuItem>()) else {
                return;
            };
            let index = usize::try_from(item.tag()).unwrap_or(usize::MAX);
            if let Some(path) = RecentFonts::load().fonts.get(index) {
                self.open_path(path);
            }
        }

        #[unsafe(method(clearRecent:))]
        fn clear_recent_action(&self, _sender: Option<&AnyObject>) {
            if let Err(e) = RecentFonts::update(|r| r.clear()) {
                self.set_status(&plain_error(tr!("Could not clear the recent list"), &e));
            }
            self.rebuild_recent_menu();
        }

        #[unsafe(method(exportFont:))]
        fn export_font_action(&self, _sender: Option<&AnyObject>) {
            self.show_export_sheet();
        }

        #[unsafe(method(newGlyph:))]
        fn new_glyph_action(&self, _sender: Option<&AnyObject>) {
            self.show_new_glyph_sheet();
        }

        #[unsafe(method(createNewGlyph:))]
        fn create_new_glyph_action(&self, _sender: Option<&AnyObject>) {
            self.create_new_glyph();
        }

        #[unsafe(method(cancelNewGlyph:))]
        fn cancel_new_glyph_action(&self, _sender: Option<&AnyObject>) {
            self.close_new_glyph_sheet();
        }

        #[unsafe(method(deleteGlyph:))]
        fn delete_glyph_action(&self, _sender: Option<&AnyObject>) {
            self.delete_field_glyph();
        }

        #[unsafe(method(deriveGlyph:))]
        fn derive_glyph_action(&self, _sender: Option<&AnyObject>) {
            self.derive_field_glyph();
        }

        #[unsafe(method(redrawLigature:))]
        fn redraw_ligature_action(&self, _sender: Option<&AnyObject>) {
            self.redraw_field_ligature();
        }

        #[unsafe(method(drawLeftForm:))]
        fn draw_left_form_action(&self, _sender: Option<&AnyObject>) {
            self.draw_field_left_form();
        }

        #[unsafe(method(drawWideForm:))]
        fn draw_wide_form_action(&self, _sender: Option<&AnyObject>) {
            self.draw_field_wide_form();
        }

        #[unsafe(method(addFlourish:))]
        fn add_flourish_action(&self, _sender: Option<&AnyObject>) {
            self.flourish_field_glyph(false);
        }

        #[unsafe(method(removeFlourish:))]
        fn remove_flourish_action(&self, _sender: Option<&AnyObject>) {
            self.flourish_field_glyph(true);
        }

        #[unsafe(method(deriveAllGlyphs:))]
        fn derive_all_glyphs_action(&self, _sender: Option<&AnyObject>) {
            self.derive_all_glyphs();
        }

        #[unsafe(method(applySuggestion:))]
        fn apply_suggestion_action(&self, _sender: Option<&AnyObject>) {
            self.apply_suggestion();
        }

        #[unsafe(method(copyBriefing:))]
        fn copy_briefing_action(&self, _sender: Option<&AnyObject>) {
            self.copy_briefing();
        }

        #[unsafe(method(autoKern:))]
        fn auto_kern_action(&self, _sender: Option<&AnyObject>) {
            self.auto_kern(false);
        }

        #[unsafe(method(autoKernWords:))]
        fn auto_kern_words_action(&self, _sender: Option<&AnyObject>) {
            self.auto_kern(true);
        }

        #[unsafe(method(stopAutoKern:))]
        fn stop_auto_kern_action(&self, _sender: Option<&AnyObject>) {
            self.stop_auto_kern();
        }

        #[unsafe(method(autoKernCancel:))]
        fn auto_kern_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_auto_kern();
        }

        #[unsafe(method(autoKernVertical:))]
        fn auto_kern_vertical_action(&self, _sender: Option<&AnyObject>) {
            self.auto_kern_vertical();
        }

        #[unsafe(method(verticalText:))]
        fn vertical_text_action(&self, _sender: Option<&AnyObject>) {
            self.toggle_vertical_text();
        }

        #[unsafe(method(proportionalAdvances:))]
        fn proportional_advances_action(&self, _sender: Option<&AnyObject>) {
            self.toggle_proportional();
        }

        #[unsafe(method(joinLetters:))]
        fn join_letters_action(&self, _sender: Option<&AnyObject>) {
            self.toggle_joining();
        }

        #[unsafe(method(joinLettersCancel:))]
        fn join_letters_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_joining();
        }

        #[unsafe(method(joinReadinessConvert:))]
        fn join_readiness_convert_action(&self, _sender: Option<&AnyObject>) {
            self.convert_to_cursive();
        }

        #[unsafe(method(joinReadinessJoin:))]
        fn join_readiness_join_action(&self, _sender: Option<&AnyObject>) {
            self.close_join_readiness();
            self.start_joining();
        }

        #[unsafe(method(joinReadinessCancel:))]
        fn join_readiness_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_join_readiness();
        }

        /// File > Quit: ends every sheet and the work behind it first, so
        /// Quit always quits (AppKit will not terminate under a sheet).
        #[unsafe(method(quit:))]
        fn quit_action(&self, _sender: Option<&AnyObject>) {
            self.quit();
        }

        #[unsafe(method(naturalVariation:))]
        fn natural_variation_action(&self, _sender: Option<&AnyObject>) {
            self.toggle_variation();
        }

        #[unsafe(method(naturalVariationCancel:))]
        fn natural_variation_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_variation();
        }

        #[unsafe(method(evenColour:))]
        fn even_colour_action(&self, _sender: Option<&AnyObject>) {
            self.even_colour();
        }

        #[unsafe(method(evenLetters:))]
        fn even_letters_action(&self, _sender: Option<&AnyObject>) {
            self.even_letters();
        }

        #[unsafe(method(onePen:))]
        fn one_pen_action(&self, _sender: Option<&AnyObject>) {
            self.toggle_one_pen();
        }

        #[unsafe(method(evenColourCancel:))]
        fn even_colour_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_even();
        }

        #[unsafe(method(balanceSet:))]
        fn balance_set_action(&self, _sender: Option<&AnyObject>) {
            self.balance_set();
        }

        #[unsafe(method(balanceCancel:))]
        fn balance_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_balance();
        }

        #[unsafe(method(composeStale:))]
        fn compose_stale_action(&self, _sender: Option<&AnyObject>) {
            self.compose_stale();
        }

        #[unsafe(method(composeStaleCancel:))]
        fn compose_stale_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_compose_stale();
        }

        #[unsafe(method(showComposeHan:))]
        fn show_compose_han_action(&self, _sender: Option<&AnyObject>) {
            self.show_compose_han();
        }

        #[unsafe(method(composeHanWhat:))]
        fn compose_han_what_action(&self, _sender: Option<&AnyObject>) {
            if let Some(sheet) = self.ivars().compose_han_sheet.borrow().as_ref() {
                sheet.follow();
            }
        }

        #[unsafe(method(composeHanChooseFrequency:))]
        fn compose_han_choose_frequency_action(&self, _sender: Option<&AnyObject>) {
            self.choose_compose_han_frequency();
        }

        #[unsafe(method(composeHanSaveFrequency:))]
        fn compose_han_save_frequency_action(&self, _sender: Option<&AnyObject>) {
            self.save_compose_han_frequency(true);
        }

        #[unsafe(method(composeHanClearFrequency:))]
        fn compose_han_clear_frequency_action(&self, _sender: Option<&AnyObject>) {
            self.save_compose_han_frequency(false);
        }

        #[unsafe(method(composeHanApply:))]
        fn compose_han_apply_action(&self, _sender: Option<&AnyObject>) {
            self.compose_han();
        }

        #[unsafe(method(composeHanCancel:))]
        fn compose_han_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_compose_han();
        }

        #[unsafe(method(showKerningCheck:))]
        fn show_kerning_check_action(&self, _sender: Option<&AnyObject>) {
            self.show_kerning_check();
        }

        #[unsafe(method(kerningCheckTighter:))]
        fn kerning_check_tighter_action(&self, _sender: Option<&AnyObject>) {
            self.nudge_kerning_check(-ids::KERNING_CHECK_STEP);
        }

        #[unsafe(method(kerningCheckLooser:))]
        fn kerning_check_looser_action(&self, _sender: Option<&AnyObject>) {
            self.nudge_kerning_check(ids::KERNING_CHECK_STEP);
        }

        #[unsafe(method(kerningCheckThisPairOnly:))]
        fn kerning_check_this_pair_only_action(&self, _sender: Option<&AnyObject>) {
            self.draw_kerning_check();
        }

        #[unsafe(method(kerningCheckAccept:))]
        fn kerning_check_accept_action(&self, _sender: Option<&AnyObject>) {
            self.accept_kerning_check();
        }

        #[unsafe(method(kerningCheckSkip:))]
        fn kerning_check_skip_action(&self, _sender: Option<&AnyObject>) {
            self.skip_kerning_check();
        }

        #[unsafe(method(kerningCheckHandBack:))]
        fn kerning_check_hand_back_action(&self, _sender: Option<&AnyObject>) {
            self.hand_back_colliding_pairs();
        }

        #[unsafe(method(kerningCheckDone:))]
        fn kerning_check_done_action(&self, _sender: Option<&AnyObject>) {
            self.close_kerning_check();
        }

        #[unsafe(method(openEditor:))]
        fn open_editor_action(&self, _sender: Option<&AnyObject>) {
            let name = self
                .ivars()
                .editor_field
                .get()
                .map(|f| f.stringValue().to_string())
                .unwrap_or_default();
            self.open_editor(name.trim());
        }

        #[unsafe(method(editorPenApply:))]
        fn editor_pen_apply_action(&self, _sender: Option<&AnyObject>) {
            self.editor_apply_pen();
        }

        #[unsafe(method(editorPenShape:))]
        fn editor_pen_shape_action(&self, _sender: Option<&AnyObject>) {
            if let Some(editor) = self.ivars().editor.borrow().as_ref() {
                editor.show_pen_rows();
            }
        }

        #[unsafe(method(editorFollowStyle:))]
        fn editor_follow_style_action(&self, _sender: Option<&AnyObject>) {
            self.editor_follow_style();
        }

        #[unsafe(method(editorPenShare:))]
        fn editor_pen_share_action(&self, _sender: Option<&AnyObject>) {
            self.editor_pen_share();
        }

        #[unsafe(method(editorStyleOnly:))]
        fn editor_style_only_action(&self, _sender: Option<&AnyObject>) {
            self.editor_style_only();
        }

        #[unsafe(method(styleOnlyChanged:))]
        fn style_only_changed_action(&self, _sender: Option<&AnyObject>) {
            self.main_style_only();
        }

        #[unsafe(method(editorMatchFamily:))]
        fn editor_match_family_action(&self, _sender: Option<&AnyObject>) {
            self.editor_match_family();
        }

        #[unsafe(method(editorScriptStyle:))]
        fn editor_script_style_action(&self, _sender: Option<&AnyObject>) {
            self.editor_script_style();
        }

        #[unsafe(method(editorBake:))]
        fn editor_bake_action(&self, _sender: Option<&AnyObject>) {
            self.editor_bake();
        }

        #[unsafe(method(editorSetLigature:))]
        fn editor_set_ligature_action(&self, _sender: Option<&AnyObject>) {
            self.editor_set_ligature();
        }

        #[unsafe(method(editorAddStroke:))]
        fn editor_add_stroke_action(&self, _sender: Option<&AnyObject>) {
            self.editor_add_stroke();
        }

        #[unsafe(method(editorDeleteStroke:))]
        fn editor_delete_stroke_action(&self, _sender: Option<&AnyObject>) {
            self.editor_delete_stroke();
        }

        #[unsafe(method(editorJoinChoice:))]
        fn editor_join_choice_action(&self, _sender: Option<&AnyObject>) {
            self.editor_join_choice();
        }

        #[unsafe(method(editorApexChoice:))]
        fn editor_apex_choice_action(&self, _sender: Option<&AnyObject>) {
            self.editor_apex_choice();
        }

        #[unsafe(method(editorEndChoice:))]
        fn editor_end_choice_action(&self, _sender: Option<&AnyObject>) {
            self.editor_end_choice();
        }

        #[unsafe(method(editorRoleChoice:))]
        fn editor_role_choice_action(&self, _sender: Option<&AnyObject>) {
            self.editor_role_choice();
        }

        #[unsafe(method(editorExtractStrokes:))]
        fn editor_extract_strokes_action(&self, _sender: Option<&AnyObject>) {
            self.editor_extract_strokes();
        }

        #[unsafe(method(editorAddPoint:))]
        fn editor_add_point_action(&self, _sender: Option<&AnyObject>) {
            if let Some(editor) = self.ivars().editor.borrow().clone() {
                editor.view.add_point();
            }
        }

        #[unsafe(method(editorDeletePoint:))]
        fn editor_delete_point_action(&self, _sender: Option<&AnyObject>) {
            if let Some(editor) = self.ivars().editor.borrow().clone() {
                editor.view.delete_point();
            }
        }

        #[unsafe(method(toggleNeighbours:))]
        fn toggle_neighbours_action(&self, _sender: Option<&AnyObject>) {
            if let Some(editor) = self.ivars().editor.borrow().clone() {
                editor.view.toggle_neighbours();
            }
        }

        #[unsafe(method(toggleOutlinePoints:))]
        fn toggle_outline_points_action(&self, _sender: Option<&AnyObject>) {
            if let Some(editor) = self.ivars().editor.borrow().clone() {
                editor.view.toggle_outline_points();
            }
        }

        /// The main window changed size: note its frame for the next start.
        /// AppKit sends this for every step of a drag.
        #[unsafe(method(windowDidResize:))]
        fn window_did_resize(&self, _notification: Option<&NSNotification>) {
            self.note_window_frame();
        }

        /// The main window moved: note its frame for the next start.
        #[unsafe(method(windowDidMove:))]
        fn window_did_move(&self, _notification: Option<&NSNotification>) {
            self.note_window_frame();
        }

        #[unsafe(method(clearOutlineCorrections:))]
        fn clear_outline_corrections_action(&self, _sender: Option<&AnyObject>) {
            self.clear_field_corrections();
        }

        #[unsafe(method(absorbOutlineOverrides:))]
        fn absorb_outline_overrides_action(&self, _sender: Option<&AnyObject>) {
            self.absorb_field_corrections();
        }

        #[unsafe(method(fitSkeletonToOutline:))]
        fn fit_skeleton_to_outline_action(&self, _sender: Option<&AnyObject>) {
            self.fit_field_skeleton();
        }

        #[unsafe(method(editorZoomFit:))]
        fn editor_zoom_fit_action(&self, _sender: Option<&AnyObject>) {
            if let Some(editor) = self.ivars().editor.borrow().clone() {
                editor.view.zoom_to_fit();
            }
        }

        #[unsafe(method(editorPrevGlyph:))]
        fn editor_prev_glyph_action(&self, _sender: Option<&AnyObject>) {
            self.editor_step_glyph(-1);
        }

        #[unsafe(method(editorNextGlyph:))]
        fn editor_next_glyph_action(&self, _sender: Option<&AnyObject>) {
            self.editor_step_glyph(1);
        }

        #[unsafe(method(chooseExportPath:))]
        fn choose_export_path_action(&self, _sender: Option<&AnyObject>) {
            self.choose_export_path();
        }

        #[unsafe(method(exportFormatChanged:))]
        fn export_format_changed_action(&self, _sender: Option<&AnyObject>) {
            if let Some(sheet) = self.ivars().export.borrow().as_ref() {
                sheet.apply_format();
            }
        }

        #[unsafe(method(runExport:))]
        fn run_export_action(&self, _sender: Option<&AnyObject>) {
            self.run_export();
        }

        #[unsafe(method(cancelExport:))]
        fn cancel_export_action(&self, _sender: Option<&AnyObject>) {
            self.close_export_sheet();
        }

        #[unsafe(method(exportWebSpecimen:))]
        fn export_web_specimen_action(&self, _sender: Option<&AnyObject>) {
            self.show_web_specimen_sheet();
        }

        #[unsafe(method(releaseWeb:))]
        fn release_web_action(&self, _sender: Option<&AnyObject>) {
            self.show_release_web_sheet();
        }

        #[unsafe(method(releaseWebChanged:))]
        fn release_web_changed_action(&self, _sender: Option<&AnyObject>) {
            if let Some(sheet) = self.ivars().release_web.borrow().as_ref() {
                sheet.follow_inputs();
            }
        }

        #[unsafe(method(chooseReleaseWebPages:))]
        fn choose_release_web_pages_action(&self, _sender: Option<&AnyObject>) {
            self.choose_release_web_folder(true);
        }

        #[unsafe(method(chooseReleaseWebPath:))]
        fn choose_release_web_path_action(&self, _sender: Option<&AnyObject>) {
            self.choose_release_web_folder(false);
        }

        #[unsafe(method(runReleaseWeb:))]
        fn run_release_web_action(&self, _sender: Option<&AnyObject>) {
            self.run_release_web();
        }

        #[unsafe(method(cancelReleaseWeb:))]
        fn cancel_release_web_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_release_web();
        }

        #[unsafe(method(printSamplePage:))]
        fn print_sample_page_action(&self, _sender: Option<&AnyObject>) {
            self.print_sample_page();
        }

        #[unsafe(method(samplePrintDidRun:success:contextInfo:))]
        fn sample_print_did_run(
            &self,
            operation: &objc2_app_kit::NSPrintOperation,
            success: bool,
            _context: *mut std::ffi::c_void,
        ) {
            let printer = operation.printInfo().printer().name().to_string();
            self.sample_print_done(success, &printer);
        }

        #[unsafe(method(showSamplePhrases:))]
        fn show_sample_phrases_action(&self, _sender: Option<&AnyObject>) {
            self.show_sample_phrases_sheet();
        }

        #[unsafe(method(saveSamplePhrases:))]
        fn save_sample_phrases_action(&self, _sender: Option<&AnyObject>) {
            self.save_sample_phrases();
        }

        #[unsafe(method(cancelSamplePhrases:))]
        fn cancel_sample_phrases_action(&self, _sender: Option<&AnyObject>) {
            self.close_sample_phrases_sheet();
        }

        #[unsafe(method(chooseWebSpecimenPath:))]
        fn choose_web_specimen_path_action(&self, _sender: Option<&AnyObject>) {
            self.choose_web_specimen_path();
        }

        #[unsafe(method(runWebSpecimen:))]
        fn run_web_specimen_action(&self, _sender: Option<&AnyObject>) {
            self.run_web_specimen();
        }

        #[unsafe(method(cancelWebSpecimen:))]
        fn cancel_web_specimen_action(&self, _sender: Option<&AnyObject>) {
            self.close_web_specimen_sheet();
        }

        #[unsafe(method(showMasters:))]
        fn show_masters_action(&self, _sender: Option<&AnyObject>) {
            self.show_masters_sheet();
        }

        #[unsafe(method(showCompare:))]
        fn show_compare_action(&self, _sender: Option<&AnyObject>) {
            self.show_compare_sheet();
        }

        #[unsafe(method(chooseComparePath:))]
        fn choose_compare_path_action(&self, _sender: Option<&AnyObject>) {
            self.choose_compare_path();
        }

        #[unsafe(method(runCompare:))]
        fn run_compare_action(&self, _sender: Option<&AnyObject>) {
            self.run_compare();
        }

        #[unsafe(method(compareClose:))]
        fn compare_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_compare_sheet();
        }

        #[unsafe(method(showNotes:))]
        fn show_notes_action(&self, _sender: Option<&AnyObject>) {
            self.show_notes_sheet();
        }

        #[unsafe(method(notesClose:))]
        fn notes_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_notes_sheet();
        }

        #[unsafe(method(showHistory:))]
        fn show_history_action(&self, _sender: Option<&AnyObject>) {
            self.show_history_sheet();
        }

        #[unsafe(method(historyClose:))]
        fn history_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_history_sheet();
        }

        #[unsafe(method(historyDates:))]
        fn history_dates_action(&self, _sender: Option<&AnyObject>) {
            if let Some(sheet) = self.ivars().history.borrow().clone() {
                sheet.follow_dates();
                sheet.show_error("");
            }
            self.refresh_history_sheet();
        }

        #[unsafe(method(historyUndo:))]
        fn history_undo_action(&self, _sender: Option<&AnyObject>) {
            self.history_undo();
        }

        #[unsafe(method(historyRow:))]
        fn history_row_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            if let Some(index) = index.and_then(|i| usize::try_from(i).ok()) {
                self.history_choose(index);
            }
        }

        #[unsafe(method(notesAdd:))]
        fn notes_add_action(&self, _sender: Option<&AnyObject>) {
            self.notes_add();
        }

        #[unsafe(method(notesOpenOnly:))]
        fn notes_open_only_action(&self, _sender: Option<&AnyObject>) {
            self.refresh_notes_sheet();
        }

        #[unsafe(method(notesRow:))]
        fn notes_row_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            if let Some(index) = index.and_then(|i| usize::try_from(i).ok()) {
                self.notes_choose(index);
            }
        }

        #[unsafe(method(notesResolve:))]
        fn notes_resolve_action(&self, _sender: Option<&AnyObject>) {
            self.notes_resolve();
        }

        #[unsafe(method(notesUndoChange:))]
        fn notes_undo_change_action(&self, _sender: Option<&AnyObject>) {
            self.notes_undo_change();
        }

        #[unsafe(method(notesReopen:))]
        fn notes_reopen_action(&self, _sender: Option<&AnyObject>) {
            self.notes_change(loveletter_font::notes::reopen);
        }

        #[unsafe(method(notesDelete:))]
        fn notes_delete_action(&self, _sender: Option<&AnyObject>) {
            self.notes_change(loveletter_font::notes::delete);
        }

        #[unsafe(method(notesMarkRegion:))]
        fn notes_mark_region_action(&self, _sender: Option<&AnyObject>) {
            self.notes_mark_region();
        }

        #[unsafe(method(showCheck:))]
        fn show_check_action(&self, _sender: Option<&AnyObject>) {
            self.show_check_sheet();
        }

        #[unsafe(method(showProof:))]
        fn show_proof_action(&self, _sender: Option<&AnyObject>) {
            self.show_proof_sheet();
        }

        #[unsafe(method(proofClose:))]
        fn proof_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_proof_sheet();
        }

        #[unsafe(method(runProof:))]
        fn run_proof_action(&self, _sender: Option<&AnyObject>) {
            self.request_proof();
        }

        #[unsafe(method(proofPageChanged:))]
        fn proof_page_changed_action(&self, _sender: Option<&AnyObject>) {
            if let Some(sheet) = self.ivars().proof.borrow().as_ref() {
                sheet.page_changed();
            }
        }

        #[unsafe(method(chooseProofAgainst:))]
        fn choose_proof_against_action(&self, _sender: Option<&AnyObject>) {
            self.choose_proof_against();
        }

        #[unsafe(method(openProofRow:))]
        fn open_proof_row_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            if let (Some(index), Some(sheet)) = (
                index.and_then(|i| usize::try_from(i).ok()),
                self.ivars().proof.borrow().as_ref(),
            ) {
                sheet.open_row(index);
            }
        }

        #[unsafe(method(checkClose:))]
        fn check_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_check_sheet();
        }

        #[unsafe(method(showCompareChars:))]
        fn show_compare_chars_action(&self, _sender: Option<&AnyObject>) {
            self.show_compare_chars_sheet();
        }

        #[unsafe(method(showBlindReading:))]
        fn show_blind_reading_action(&self, _sender: Option<&AnyObject>) {
            self.show_reading_sheet();
        }

        #[unsafe(method(readingFollow:))]
        fn reading_follow_action(&self, _sender: Option<&AnyObject>) {
            if let Some(sheet) = self.ivars().reading.borrow().as_ref() {
                sheet.follow();
            }
        }

        #[unsafe(method(readingChoose:))]
        fn reading_choose_action(&self, sender: Option<&AnyObject>) {
            let choice = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .and_then(|b| crate::reading::Choice::of_tag(b.tag()));
            if let Some(choice) = choice {
                self.reading_choose(choice);
            }
        }

        #[unsafe(method(readingWrite:))]
        fn reading_write_action(&self, _sender: Option<&AnyObject>) {
            self.reading_write();
        }

        #[unsafe(method(readingShowFolder:))]
        fn reading_show_folder_action(&self, _sender: Option<&AnyObject>) {
            self.reading_show_folder();
        }

        #[unsafe(method(readingScore:))]
        fn reading_score_action(&self, _sender: Option<&AnyObject>) {
            self.reading_score();
        }

        #[unsafe(method(readingRead:))]
        fn reading_read_action(&self, _sender: Option<&AnyObject>) {
            self.reading_read();
        }

        #[unsafe(method(readingClose:))]
        fn reading_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_reading_sheet();
        }

        #[unsafe(method(showCompareText:))]
        fn show_compare_text_action(&self, _sender: Option<&AnyObject>) {
            self.show_compare_text();
        }

        #[unsafe(method(compareTextClose:))]
        fn compare_text_close_action(&self, _sender: Option<&AnyObject>) {
            // The window is kept, with its rows, to open again; its
            // picture goes until then.
            if let Some(window) = self.ivars().compare_text.borrow().as_ref() {
                window.window.close();
                window.clear_picture();
            }
        }

        #[unsafe(method(compareTextSourceChanged:))]
        fn compare_text_source_changed_action(&self, _sender: Option<&AnyObject>) {
            if let Some(window) = self.ivars().compare_text.borrow().as_ref() {
                window.source_changed();
            }
        }

        #[unsafe(method(compareTextChoose:))]
        fn compare_text_choose_action(&self, _sender: Option<&AnyObject>) {
            self.choose_compare_text_font();
        }

        #[unsafe(method(compareTextAdd:))]
        fn compare_text_add_action(&self, _sender: Option<&AnyObject>) {
            self.add_compare_text_row();
        }

        #[unsafe(method(compareTextRemove:))]
        fn compare_text_remove_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .and_then(|b| usize::try_from(b.tag()).ok());
            if let (Some(index), Some(window)) =
                (index, self.ivars().compare_text.borrow().as_ref())
            {
                window.remove_row(self.mtm(), self, index);
            }
            self.set_compare_text_rows(true);
        }

        #[unsafe(method(runCompareChars:))]
        fn run_compare_chars_action(&self, _sender: Option<&AnyObject>) {
            self.run_compare_chars();
        }

        #[unsafe(method(compareCharsClose:))]
        fn compare_chars_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_compare_chars_sheet();
        }

        #[unsafe(method(openCompareCharsRow:))]
        fn open_compare_chars_row_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            let glyph = index
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| self.ivars().compare_chars.borrow().as_ref()?.glyph(i));
            if let Some(glyph) = glyph {
                self.open_editor(&glyph);
            }
        }

        #[unsafe(method(checkFix:))]
        fn check_fix_action(&self, _sender: Option<&AnyObject>) {
            self.check_fix();
        }

        #[unsafe(method(checkRelease:))]
        fn check_release_action(&self, _sender: Option<&AnyObject>) {
            self.check_release();
        }

        #[unsafe(method(showHintCheck:))]
        fn show_hint_check_action(&self, _sender: Option<&AnyObject>) {
            self.show_hint_check_sheet();
        }

        #[unsafe(method(hintCheckClose:))]
        fn hint_check_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_hint_check_sheet();
        }

        #[unsafe(method(openHintCheckRow:))]
        fn open_hint_check_row_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            if let Some(index) = index.and_then(|i| usize::try_from(i).ok()) {
                self.open_hint_check_row(index);
            }
        }

        #[unsafe(method(showPenAdvice:))]
        fn show_pen_advice_action(&self, _sender: Option<&AnyObject>) {
            self.show_pen_advice(false);
        }

        #[unsafe(method(editorPenAdvice:))]
        fn editor_pen_advice_action(&self, _sender: Option<&AnyObject>) {
            self.show_pen_advice(true);
        }

        #[unsafe(method(penAdviceChoose:))]
        fn pen_advice_choose_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .and_then(|b| usize::try_from(b.tag()).ok());
            if let (Some(index), Some(sheet)) = (index, self.ivars().pen_advice.borrow().as_ref()) {
                sheet.choose(index);
            }
        }

        #[unsafe(method(penAdviceApply:))]
        fn pen_advice_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_pen_advice();
        }

        #[unsafe(method(penAdviceClose:))]
        fn pen_advice_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_pen_advice();
        }

        #[unsafe(method(showRebuild:))]
        fn show_rebuild_action(&self, _sender: Option<&AnyObject>) {
            self.show_rebuild();
        }

        #[unsafe(method(rebuildChoose:))]
        fn rebuild_choose_action(&self, _sender: Option<&AnyObject>) {
            self.follow_rebuild();
        }

        #[unsafe(method(rebuildChooseFont:))]
        fn rebuild_choose_font_action(&self, _sender: Option<&AnyObject>) {
            self.choose_rebuild_font();
        }

        #[unsafe(method(rebuildApply:))]
        fn rebuild_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_rebuild();
        }

        #[unsafe(method(rebuildCancel:))]
        fn rebuild_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_rebuild();
        }

        #[unsafe(method(showJoinCheck:))]
        fn show_join_check_action(&self, _sender: Option<&AnyObject>) {
            self.show_join_check_sheet();
        }

        #[unsafe(method(joinCheckClose:))]
        fn join_check_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_join_check_sheet();
        }

        #[unsafe(method(markJoinGood:))]
        fn mark_join_good_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            if let Some(index) = index.and_then(|i| usize::try_from(i).ok()) {
                self.mark_join(index, loveletter_font::join_marks::JoinVerdict::Good);
            }
        }

        #[unsafe(method(markJoinBad:))]
        fn mark_join_bad_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            if let Some(index) = index.and_then(|i| usize::try_from(i).ok()) {
                self.mark_join(index, loveletter_font::join_marks::JoinVerdict::Bad);
            }
        }

        #[unsafe(method(connectJoin:))]
        fn connect_join_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            if let Some(index) = index.and_then(|i| usize::try_from(i).ok()) {
                self.connect_join(index);
            }
        }

        #[unsafe(method(learnJoinMarks:))]
        fn learn_join_marks_action(&self, _sender: Option<&AnyObject>) {
            self.learn_join_marks();
        }

        #[unsafe(method(clearJoinMarks:))]
        fn clear_join_marks_action(&self, _sender: Option<&AnyObject>) {
            self.clear_join_marks();
        }

        #[unsafe(method(openJoinCheckRow:))]
        fn open_join_check_row_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            if let Some(index) = index.and_then(|i| usize::try_from(i).ok()) {
                self.open_join_check_row(index);
            }
        }

        #[unsafe(method(openCheckRow:))]
        fn open_check_row_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            if let Some(index) = index.and_then(|i| usize::try_from(i).ok()) {
                self.open_check_row(index);
            }
        }

        #[unsafe(method(mastersSetAxes:))]
        fn masters_set_axes_action(&self, _sender: Option<&AnyObject>) {
            self.masters_set_axes();
        }

        #[unsafe(method(masterSet:))]
        fn master_set_action(&self, _sender: Option<&AnyObject>) {
            self.master_set();
        }

        #[unsafe(method(masterRemove:))]
        fn master_remove_action(&self, _sender: Option<&AnyObject>) {
            self.master_remove();
        }

        #[unsafe(method(mastersClose:))]
        fn masters_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_masters_sheet();
        }

        #[unsafe(method(showSpacing:))]
        fn show_spacing_action(&self, _sender: Option<&AnyObject>) {
            self.show_spacing_sheet();
        }

        #[unsafe(method(spacingSetSidebearings:))]
        fn spacing_set_sidebearings_action(&self, _sender: Option<&AnyObject>) {
            self.spacing_set_sidebearings();
        }

        #[unsafe(method(spacingLoadKern:))]
        fn spacing_load_kern_action(&self, _sender: Option<&AnyObject>) {
            self.spacing_load_kern();
        }

        #[unsafe(method(spacingSetKern:))]
        fn spacing_set_kern_action(&self, _sender: Option<&AnyObject>) {
            self.spacing_set_kern();
        }

        #[unsafe(method(spacingClearKern:))]
        fn spacing_clear_kern_action(&self, _sender: Option<&AnyObject>) {
            self.spacing_clear_kern();
        }

        #[unsafe(method(spacingClose:))]
        fn spacing_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_spacing_sheet();
        }

        #[unsafe(method(showMetrics:))]
        fn show_metrics_action(&self, _sender: Option<&AnyObject>) {
            self.show_metrics_sheet();
        }

        #[unsafe(method(metricsApply:))]
        fn metrics_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_metrics();
        }

        #[unsafe(method(metricsCancel:))]
        fn metrics_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_metrics_sheet();
        }

        #[unsafe(method(showCompose:))]
        fn show_compose_action(&self, _sender: Option<&AnyObject>) {
            self.show_compose_sheet();
        }

        #[unsafe(method(composeApply:))]
        fn compose_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_compose();
        }

        #[unsafe(method(composeCancel:))]
        fn compose_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_compose_sheet();
        }

        #[unsafe(method(showStructure:))]
        fn show_structure_action(&self, _sender: Option<&AnyObject>) {
            self.show_structure_sheet();
        }

        #[unsafe(method(structureApply:))]
        fn structure_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_structure();
        }

        #[unsafe(method(structureCancel:))]
        fn structure_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_structure_sheet();
        }

        #[unsafe(method(showCopy:))]
        fn show_copy_action(&self, _sender: Option<&AnyObject>) {
            self.show_copy_sheet();
        }

        #[unsafe(method(copyChoose:))]
        fn copy_choose_action(&self, _sender: Option<&AnyObject>) {
            self.choose_copy_path();
        }

        #[unsafe(method(copyApply:))]
        fn copy_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_copy();
        }

        #[unsafe(method(copyCancel:))]
        fn copy_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_copy_sheet();
        }

        #[unsafe(method(showImportFont:))]
        fn show_import_font_action(&self, _sender: Option<&AnyObject>) {
            self.show_import_sheet();
        }

        #[unsafe(method(importChoose:))]
        fn import_choose_action(&self, _sender: Option<&AnyObject>) {
            self.choose_import_path();
        }

        #[unsafe(method(importChooseOut:))]
        fn import_choose_out_action(&self, _sender: Option<&AnyObject>) {
            self.choose_import_out();
        }

        #[unsafe(method(importApply:))]
        fn import_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_import();
        }

        #[unsafe(method(importCancel:))]
        fn import_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_import();
        }

        #[unsafe(method(showKernVoice:))]
        fn show_kern_voice_action(&self, _sender: Option<&AnyObject>) {
            self.show_voice_sheet();
        }

        #[unsafe(method(voiceApply:))]
        fn voice_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_voice();
        }

        #[unsafe(method(voiceReset:))]
        fn voice_reset_action(&self, _sender: Option<&AnyObject>) {
            self.reset_voice();
        }

        #[unsafe(method(voiceFit:))]
        fn voice_fit_action(&self, _sender: Option<&AnyObject>) {
            self.fit_voice();
        }

        #[unsafe(method(voiceTeach:))]
        fn voice_teach_action(&self, _sender: Option<&AnyObject>) {
            self.teach_voice();
        }

        #[unsafe(method(voiceCancel:))]
        fn voice_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_voice();
        }

        #[unsafe(method(showRename:))]
        fn show_rename_action(&self, _sender: Option<&AnyObject>) {
            self.show_rename_sheet();
        }

        #[unsafe(method(showAddStyle:))]
        fn show_add_style_action(&self, _sender: Option<&AnyObject>) {
            self.show_add_style_sheet();
        }

        #[unsafe(method(addStyleApply:))]
        fn add_style_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_add_style();
        }

        #[unsafe(method(addStyleCancel:))]
        fn add_style_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.cancel_add_style();
        }

        #[unsafe(method(removeStyle:))]
        fn remove_style_action(&self, _sender: Option<&AnyObject>) {
            self.ask_remove_style();
        }

        #[unsafe(method(renameApply:))]
        fn rename_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_rename();
        }

        #[unsafe(method(renameCancel:))]
        fn rename_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_rename_sheet();
        }

        #[unsafe(method(showMonospace:))]
        fn show_monospace_action(&self, _sender: Option<&AnyObject>) {
            self.show_monospace_sheet();
        }

        #[unsafe(method(monospaceApply:))]
        fn monospace_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_monospace();
        }

        #[unsafe(method(monospaceProportional:))]
        fn monospace_proportional_action(&self, _sender: Option<&AnyObject>) {
            self.make_proportional();
        }

        #[unsafe(method(monospaceCancel:))]
        fn monospace_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_monospace_sheet();
        }

        #[unsafe(method(showOvershoot:))]
        fn show_overshoot_action(&self, _sender: Option<&AnyObject>) {
            self.show_overshoot_sheet();
        }

        #[unsafe(method(overshootApply:))]
        fn overshoot_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_overshoot();
        }

        #[unsafe(method(overshootCancel:))]
        fn overshoot_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_overshoot_sheet();
        }

        #[unsafe(method(showAddTemplate:))]
        fn show_add_template_action(&self, _sender: Option<&AnyObject>) {
            self.show_add_template_sheet();
        }

        #[unsafe(method(addTemplateAdd:))]
        fn add_template_add_action(&self, _sender: Option<&AnyObject>) {
            self.apply_add_template();
        }

        #[unsafe(method(addTemplateChoose:))]
        fn add_template_choose_action(&self, _sender: Option<&AnyObject>) {
            // A new choice clears an old refusal; the radio group itself
            // keeps the one choice.
            if let Some(sheet) = self.ivars().add_template.borrow().as_ref() {
                sheet.show_error("");
            }
        }

        #[unsafe(method(addTemplateCancel:))]
        fn add_template_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_add_template_sheet();
        }

        #[unsafe(method(showMoreCommands:))]
        fn show_more_commands_action(&self, _sender: Option<&AnyObject>) {
            self.show_command_sheet();
        }

        #[unsafe(method(commandSheetCommand:))]
        fn command_sheet_command_action(&self, _sender: Option<&AnyObject>) {
            let sheet = self.ivars().command_sheet.borrow().clone();
            if let Some(sheet) = sheet {
                sheet.follow_command(self.mtm(), self, ProtocolObject::from_ref(self));
            }
        }

        #[unsafe(method(commandSheetEdited:))]
        fn command_sheet_edited_action(&self, _sender: Option<&AnyObject>) {
            let sheet = self.ivars().command_sheet.borrow().clone();
            if let Some(sheet) = sheet {
                sheet.follow_fields();
            }
        }

        #[unsafe(method(commandSheetRun:))]
        fn command_sheet_run_action(&self, _sender: Option<&AnyObject>) {
            self.run_command_sheet(false);
        }

        #[unsafe(method(commandSheetPreview:))]
        fn command_sheet_preview_action(&self, _sender: Option<&AnyObject>) {
            self.run_command_sheet(true);
        }

        #[unsafe(method(commandSheetClose:))]
        fn command_sheet_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_command_sheet();
        }

        #[unsafe(method(commandSheetChoose:))]
        fn command_sheet_choose_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            let sheet = self.ivars().command_sheet.borrow().clone();
            if let (Some(sheet), Some(index)) = (sheet, index) {
                sheet.choose_path(self.mtm(), usize::try_from(index).unwrap_or(0));
            }
        }

        #[unsafe(method(showAdvance:))]
        fn show_advance_action(&self, _sender: Option<&AnyObject>) {
            self.show_advance_sheet();
        }

        #[unsafe(method(advanceApply:))]
        fn advance_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_advance();
        }

        #[unsafe(method(advanceCancel:))]
        fn advance_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_advance_sheet();
        }

        #[unsafe(method(showAperture:))]
        fn show_aperture_action(&self, _sender: Option<&AnyObject>) {
            self.show_aperture_sheet();
        }

        #[unsafe(method(apertureApply:))]
        fn aperture_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_aperture();
        }

        #[unsafe(method(apertureCancel:))]
        fn aperture_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_aperture_sheet();
        }

        #[unsafe(method(showKerningGroups:))]
        fn show_kerning_groups_action(&self, _sender: Option<&AnyObject>) {
            self.show_groups_sheet();
        }

        #[unsafe(method(groupsChosen:))]
        fn groups_chosen_action(&self, _sender: Option<&AnyObject>) {
            self.show_chosen_group();
        }

        #[unsafe(method(groupsSet:))]
        fn groups_set_action(&self, _sender: Option<&AnyObject>) {
            self.set_group();
        }

        #[unsafe(method(groupsCancel:))]
        fn groups_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_groups_sheet();
        }

        #[unsafe(method(showKerningPairs:))]
        fn show_kerning_pairs_action(&self, _sender: Option<&AnyObject>) {
            self.show_pairs_sheet();
        }

        #[unsafe(method(pairsFollow:))]
        fn pairs_follow_action(&self, _sender: Option<&AnyObject>) {
            self.follow_pairs_sheet();
        }

        #[unsafe(method(pairsRow:))]
        fn pairs_row_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            if let Some(index) = index.and_then(|i| usize::try_from(i).ok()) {
                self.pairs_choose(index);
            }
        }

        #[unsafe(method(pairsMarkGood:))]
        fn pairs_mark_good_action(&self, _sender: Option<&AnyObject>) {
            self.mark_pair(loveletter_font::kern_marks::KernVerdict::Good);
        }

        #[unsafe(method(pairsClearMark:))]
        fn pairs_clear_mark_action(&self, _sender: Option<&AnyObject>) {
            self.mark_pair(loveletter_font::kern_marks::KernVerdict::Clear);
        }

        #[unsafe(method(pairsClose:))]
        fn pairs_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_pairs_sheet();
        }

        #[unsafe(method(showReferenceFonts:))]
        fn show_reference_fonts_action(&self, _sender: Option<&AnyObject>) {
            self.show_references_sheet();
        }

        #[unsafe(method(referencesRow:))]
        fn references_row_action(&self, sender: Option<&AnyObject>) {
            let index = sender
                .and_then(|s| s.downcast_ref::<NSButton>())
                .map(|b| b.tag());
            if let Some(index) = index.and_then(|i| usize::try_from(i).ok()) {
                self.references_choose(index);
            }
        }

        #[unsafe(method(referencesGood:))]
        fn references_good_action(&self, _sender: Option<&AnyObject>) {
            self.mark_reference(Some(loveletter_font::kern_reference::ReferenceVerdict::Good));
        }

        #[unsafe(method(referencesBad:))]
        fn references_bad_action(&self, _sender: Option<&AnyObject>) {
            self.mark_reference(Some(loveletter_font::kern_reference::ReferenceVerdict::Bad));
        }

        #[unsafe(method(referencesClear:))]
        fn references_clear_action(&self, _sender: Option<&AnyObject>) {
            self.mark_reference(None);
        }

        #[unsafe(method(referencesSet:))]
        fn references_set_action(&self, _sender: Option<&AnyObject>) {
            self.use_reference_voice();
        }

        #[unsafe(method(referencesClose:))]
        fn references_close_action(&self, _sender: Option<&AnyObject>) {
            self.close_references_sheet();
        }

        #[unsafe(method(showMarks:))]
        fn show_marks_action(&self, _sender: Option<&AnyObject>) {
            self.show_marks_sheet();
        }

        #[unsafe(method(marksChosen:))]
        fn marks_chosen_action(&self, _sender: Option<&AnyObject>) {
            self.show_chosen_mark();
        }

        #[unsafe(method(marksKind:))]
        fn marks_kind_action(&self, _sender: Option<&AnyObject>) {
            if let Some(sheet) = self.ivars().marks.borrow().as_ref() {
                sheet.show_kind();
            }
        }

        #[unsafe(method(marksApply:))]
        fn marks_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_mark();
        }

        #[unsafe(method(marksCancel:))]
        fn marks_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_marks_sheet();
        }

        #[unsafe(method(marksDelete:))]
        fn marks_delete_action(&self, _sender: Option<&AnyObject>) {
            self.delete_mark();
        }

        #[unsafe(method(showPlacements:))]
        fn show_placements_action(&self, _sender: Option<&AnyObject>) {
            self.show_placements_sheet();
        }

        #[unsafe(method(placementsChosen:))]
        fn placements_chosen_action(&self, _sender: Option<&AnyObject>) {
            self.show_chosen_placement();
        }

        #[unsafe(method(placementsPlace:))]
        fn placements_place_action(&self, _sender: Option<&AnyObject>) {
            self.change_placement(ids::PlacementAction::Placed);
        }

        #[unsafe(method(placementsMove:))]
        fn placements_move_action(&self, _sender: Option<&AnyObject>) {
            self.change_placement(ids::PlacementAction::Moved);
        }

        #[unsafe(method(placementsRemove:))]
        fn placements_remove_action(&self, _sender: Option<&AnyObject>) {
            self.change_placement(ids::PlacementAction::Removed);
        }

        #[unsafe(method(placementsDone:))]
        fn placements_done_action(&self, _sender: Option<&AnyObject>) {
            self.close_placements_sheet();
        }

        #[unsafe(method(showParts:))]
        fn show_parts_action(&self, _sender: Option<&AnyObject>) {
            self.show_parts_sheet();
        }

        #[unsafe(method(partsAdd:))]
        fn parts_add_action(&self, _sender: Option<&AnyObject>) {
            self.change_parts(ids::PartAction::Added);
        }

        #[unsafe(method(partsLink:))]
        fn parts_link_action(&self, _sender: Option<&AnyObject>) {
            self.change_parts(ids::PartAction::Linked);
        }

        #[unsafe(method(partsRemove:))]
        fn parts_remove_action(&self, _sender: Option<&AnyObject>) {
            self.change_parts(ids::PartAction::Removed);
        }

        #[unsafe(method(partsDetach:))]
        fn parts_detach_action(&self, _sender: Option<&AnyObject>) {
            self.change_parts(ids::PartAction::Detached);
        }

        #[unsafe(method(partsDone:))]
        fn parts_done_action(&self, _sender: Option<&AnyObject>) {
            self.close_parts_sheet();
        }

        #[unsafe(method(linkLookalikes:))]
        fn link_lookalikes_action(&self, _sender: Option<&AnyObject>) {
            self.link_look_alikes();
        }

        #[unsafe(method(spaceFont:))]
        fn space_font_action(&self, _sender: Option<&AnyObject>) {
            self.space_font();
        }

        #[unsafe(method(redrawFont:))]
        fn redraw_font_action(&self, _sender: Option<&AnyObject>) {
            self.redraw_font();
        }

        #[unsafe(method(addCodeLigatures:))]
        fn add_code_ligatures_action(&self, _sender: Option<&AnyObject>) {
            self.add_code_ligatures();
        }

        #[unsafe(method(showSidebearings:))]
        fn show_sidebearings_action(&self, _sender: Option<&AnyObject>) {
            self.show_sidebearings_sheet();
        }

        #[unsafe(method(sidebearingsApply:))]
        fn sidebearings_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_sidebearings();
        }

        #[unsafe(method(sidebearingsCancel:))]
        fn sidebearings_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_sidebearings_sheet();
        }

        #[unsafe(method(showTransform:))]
        fn show_transform_action(&self, _sender: Option<&AnyObject>) {
            self.show_transform_sheet();
        }

        #[unsafe(method(transformApply:))]
        fn transform_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_transform();
        }

        #[unsafe(method(transformCancel:))]
        fn transform_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_transform_sheet();
        }

        #[unsafe(method(showUnicodes:))]
        fn show_unicodes_action(&self, _sender: Option<&AnyObject>) {
            self.show_unicodes_sheet();
        }

        #[unsafe(method(unicodesApply:))]
        fn unicodes_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_unicodes();
        }

        #[unsafe(method(unicodesCancel:))]
        fn unicodes_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_unicodes_sheet();
        }

        #[unsafe(method(showAnchors:))]
        fn show_anchors_action(&self, _sender: Option<&AnyObject>) {
            self.show_anchors_sheet();
        }

        #[unsafe(method(anchorsApply:))]
        fn anchors_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_anchors();
        }

        #[unsafe(method(anchorsCancel:))]
        fn anchors_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_anchors_sheet();
        }

        #[unsafe(method(showShaping:))]
        fn show_shaping_action(&self, _sender: Option<&AnyObject>) {
            self.show_shaping_sheet();
        }

        #[unsafe(method(shapingApply:))]
        fn shaping_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_shaping(true);
        }

        #[unsafe(method(shapingClear:))]
        fn shaping_clear_action(&self, _sender: Option<&AnyObject>) {
            self.apply_shaping(false);
        }

        #[unsafe(method(shapingCancel:))]
        fn shaping_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_shaping_sheet();
        }

        #[unsafe(method(showReordering:))]
        fn show_reordering_action(&self, _sender: Option<&AnyObject>) {
            self.show_reordering_sheet();
        }

        #[unsafe(method(reorderingApply:))]
        fn reordering_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_reordering(true);
        }

        #[unsafe(method(reorderingClear:))]
        fn reordering_clear_action(&self, _sender: Option<&AnyObject>) {
            self.apply_reordering(false);
        }

        #[unsafe(method(reorderingCancel:))]
        fn reordering_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_reordering_sheet();
        }

        #[unsafe(method(showAlternate:))]
        fn show_alternate_action(&self, _sender: Option<&AnyObject>) {
            self.show_alternate_sheet();
        }

        #[unsafe(method(alternateApply:))]
        fn alternate_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_alternate(true);
        }

        #[unsafe(method(alternateRemove:))]
        fn alternate_remove_action(&self, _sender: Option<&AnyObject>) {
            self.apply_alternate(false);
        }

        #[unsafe(method(alternateCancel:))]
        fn alternate_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_alternate_sheet();
        }

        #[unsafe(method(alternateFeatureChanged:))]
        fn alternate_feature_changed_action(&self, _sender: Option<&AnyObject>) {
            if let Some(sheet) = self.ivars().alternate.borrow().clone() {
                sheet.feature_changed();
            }
            self.follow_alternate_sheet();
        }

        #[unsafe(method(showPreviewFeatures:))]
        fn show_preview_features_action(&self, _sender: Option<&AnyObject>) {
            self.show_preview_features();
        }

        #[unsafe(method(previewFeatureToggled:))]
        fn preview_feature_toggled_action(&self, sender: Option<&AnyObject>) {
            self.toggle_preview_feature(sender);
        }

        #[unsafe(method(previewLanguageChanged:))]
        fn preview_language_changed_action(&self, sender: Option<&AnyObject>) {
            self.change_preview_language(sender);
        }

        #[unsafe(method(previewVerticalToggled:))]
        fn preview_vertical_toggled_action(&self, _sender: Option<&AnyObject>) {
            // The column is drawn first, so that the pane can fit it.
            self.update_preview();
            if let Some(place) = self.ivars().preview_place.get() {
                place.show_column(self.preview_vertical_on());
            }
        }

        #[unsafe(method(showAddFeatures:))]
        fn show_add_features_action(&self, _sender: Option<&AnyObject>) {
            self.show_add_features_sheet();
        }

        #[unsafe(method(addFeaturesApply:))]
        fn add_features_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_add_features();
        }

        #[unsafe(method(addFeaturesCancel:))]
        fn add_features_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_add_features_sheet();
        }

        #[unsafe(method(addFeaturesToggled:))]
        fn add_features_toggled_action(&self, _sender: Option<&AnyObject>) {
            if let Some(sheet) = self.ivars().add_features.borrow().as_ref() {
                sheet.follow();
            }
        }

        #[unsafe(method(showKernSet:))]
        fn show_kern_set_action(&self, _sender: Option<&AnyObject>) {
            self.show_kern_sheet();
        }

        #[unsafe(method(kernSetApply:))]
        fn kern_set_apply_action(&self, _sender: Option<&AnyObject>) {
            self.apply_kern();
        }

        #[unsafe(method(kernSetCancel:))]
        fn kern_set_cancel_action(&self, _sender: Option<&AnyObject>) {
            self.close_kern_sheet();
        }

        #[unsafe(method(kernSetVertical:))]
        fn kern_set_vertical_action(&self, _sender: Option<&AnyObject>) {
            if let Some(sheet) = self.ivars().kern.borrow().clone() {
                sheet.apply_vertical_labels();
            }
            self.follow_kern_sheet();
        }

        #[unsafe(method(kernSetKeepOnly:))]
        fn kern_set_keep_only_action(&self, _sender: Option<&AnyObject>) {
            self.keep_only_kern_pair();
        }

        #[unsafe(method(previewMasterChanged:))]
        fn preview_master_changed_action(&self, _sender: Option<&AnyObject>) {
            self.update_preview();
        }

        #[unsafe(method(styleChanged:))]
        fn style_changed_action(&self, _sender: Option<&AnyObject>) {
            self.switch_style();
        }

        /// Edit > Undo: undoes the typing in the active text field while it
        /// has typing to undo, and the font's latest change otherwise.
        #[unsafe(method(undoChange:))]
        fn undo_change_action(&self, _sender: Option<&AnyObject>) {
            match self.typing_undo_manager(true) {
                Some(manager) => manager.undo(),
                None => self.step_history(true),
            }
        }

        #[unsafe(method(redoChange:))]
        fn redo_change_action(&self, _sender: Option<&AnyObject>) {
            match self.typing_undo_manager(false) {
                Some(manager) => manager.redo(),
                None => self.step_history(false),
            }
        }

        // The system's text actions reach the delegate only when no window
        // is key: the app under a blackbox test, never in front. They go on
        // to the text being typed in, as they would have from a key window.
        #[unsafe(method(cut:))]
        fn cut_action(&self, sender: Option<&AnyObject>) {
            self.pass_to_typing(sel!(cut:), sender);
        }

        #[unsafe(method(copy:))]
        fn copy_action(&self, sender: Option<&AnyObject>) {
            self.pass_to_typing(sel!(copy:), sender);
        }

        #[unsafe(method(paste:))]
        fn paste_action(&self, sender: Option<&AnyObject>) {
            self.pass_to_typing(sel!(paste:), sender);
        }

        #[unsafe(method(pasteAsPlainText:))]
        fn paste_as_plain_text_action(&self, sender: Option<&AnyObject>) {
            self.pass_to_typing(sel!(pasteAsPlainText:), sender);
        }

        #[unsafe(method(delete:))]
        fn delete_action(&self, sender: Option<&AnyObject>) {
            self.pass_to_typing(sel!(delete:), sender);
        }

        #[unsafe(method(selectAll:))]
        fn select_all_action(&self, sender: Option<&AnyObject>) {
            self.pass_to_typing(sel!(selectAll:), sender);
        }
    }
);

thread_local! {
    /// The main window's frame as last seen, waiting to be written to
    /// `settings.json`, and whether a tick has seen it already (see
    /// `Delegate::keep_noted_window_frame`).
    static NOTED_FRAME: RefCell<Option<(String, bool)>> = const { RefCell::new(None) };
}

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        // SAFETY: NSObject's `init` takes no arguments and returns an initialised object.
        unsafe { msg_send![super(this), init] }
    }

    fn build_main_window(&self, mtm: MainThreadMarker) {
        // Room for both rows of the top with the preview line at a good
        // width; the window can be made as narrow as the rows allow.
        let width = 1000.0;
        let height = 480.0;
        // SAFETY: standard initialiser; `setReleasedWhenClosed(false)` below keeps
        // ownership with our Retained handle instead of AppKit.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: see above.
        unsafe { window.setReleasedWhenClosed(false) };
        // A blackbox test makes the window transparent so it stays in the
        // accessibility tree without showing up over the person's work. The
        // one scenario that takes the window's picture asks for it drawn
        // (`LOVELETTER_UI_PICTURE`); it does so only in the test VM.
        if std::env::var("LOVELETTER_UI_TEST").is_ok()
            && std::env::var("LOVELETTER_UI_PICTURE").is_err()
        {
            window.setAlphaValue(0.0);
        }
        window.setTitle(&NSString::from_str(ids::APP_NAME));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::WINDOW_MAIN)));
        // Where the person left the window, from `settings.json`: the frame
        // lives there, not in the system's store, so each test run's window
        // is its own.
        if let Some(saved) = Settings::load().window_frame {
            let frame = NSRectFromString(&NSString::from_str(&saved));
            // A frame kept on a display that is no longer connected would
            // open the window where nobody can see it. The frame is used
            // when a good part of it lies on a screen that is there now.
            let on_a_screen = objc2_app_kit::NSScreen::screens(mtm).iter().any(|screen| {
                let shown = objc2_foundation::NSIntersectionRect(frame, screen.visibleFrame());
                shown.size.width >= 200.0 && shown.size.height >= 100.0
            });
            if frame.size.width >= 600.0 && frame.size.height >= 320.0 && on_a_screen {
                window.setFrame_display(frame, false);
            }
        }
        // The delegate outlives the window; AppKit only calls back.
        window.setDelegate(Some(ProtocolObject::from_ref(self)));

        // AppKit works out every frame in the window (see `auto_layout`).
        // The top is two rows of stacked controls, and the status line is a
        // third row along the bottom. Anchors tie the preview, the grid and the
        // sliders between them. Nothing can overlap at any size, and the
        // window's smallest size is the size that the rows need.
        let margin = 16.0;
        let gap = auto_layout::SPACING;

        // Status line along the bottom. It shows the glyph counts, then whether
        // the font is done (or, in `font score`'s words, the first thing in the
        // way and the command that fixes it). Right-aligned, it shows what
        // another process last did to the font. Each part truncates rather
        // than widen the window, and the score truncates first.
        let status = NSTextField::labelWithString(&NSString::from_str(ids::status_no_font()), mtm);
        status.setAccessibilityIdentifier(Some(&NSString::from_str(ids::STATUS_LABEL)));
        status.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
        status.setContentCompressionResistancePriority_forOrientation(
            auto_layout::GIVES_WAY + 2.0,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        let score = NSTextField::labelWithString(ns_string!(""), mtm);
        score.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SCORE_LABEL)));
        score.setAccessibilityLabel(Some(&NSString::from_str(tr!("Score"))));
        score.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
        auto_layout::stretch(&score);
        let last_change = NSTextField::labelWithString(ns_string!(""), mtm);
        last_change.setAccessibilityIdentifier(Some(&NSString::from_str(ids::LAST_CHANGE_LABEL)));
        last_change.setAlignment(NSTextAlignment::Right);
        last_change.setTextColor(Some(&NSColor::secondaryLabelColor()));
        last_change.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
        last_change.setContentCompressionResistancePriority_forOrientation(
            auto_layout::GIVES_WAY + 1.0,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        let status_row = auto_layout::row(mtm, &[&status, &score, &last_change]);

        // The top, grouped by what the person does. The first row belongs to
        // the font. From the left, it holds the style of the family that the
        // grid, preview and editor show, and where edits go. Against the right
        // it holds the glyph to open in the editor. The second row belongs to
        // the preview. The line of text, drawn below in the font, takes the
        // width, and beside it are the controls for how it is drawn.
        let style_popup = objc2_app_kit::NSPopUpButton::initWithFrame_pullsDown(
            objc2_app_kit::NSPopUpButton::alloc(mtm),
            NSRect::ZERO,
            false,
        );
        style_popup.setAccessibilityIdentifier(Some(&NSString::from_str(ids::STYLE_POPUP)));
        style_popup.setAccessibilityLabel(Some(&NSString::from_str(tr!("Style"))));
        // SAFETY: the delegate implements `styleChanged:` and outlives the button.
        unsafe {
            style_popup.setTarget(Some(self));
            style_popup.setAction(Some(sel!(styleChanged:)));
        }
        // A long style name truncates in the button, not over its neighbours.
        auto_layout::gives_way(&style_popup);
        auto_layout::width_between(&style_popup, 100.0, Some(200.0));
        // The edit scope, where the edits are made: "This style only" keeps
        // them in the open style (as `--only` does), including menu and sheet
        // edits, and the caption reports this while the box is on.
        // SAFETY: `styleOnlyChanged:` is implemented by the delegate, which outlives the box.
        let style_only = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("This style only")),
                Some(self),
                Some(sel!(styleOnlyChanged:)),
                mtm,
            )
        };
        style_only.setAccessibilityIdentifier(Some(&NSString::from_str(ids::STYLE_ONLY)));
        style_only.setEnabled(false);
        let edit_scope = NSTextField::labelWithString(ns_string!(""), mtm);
        edit_scope.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDIT_SCOPE)));
        edit_scope.setTextColor(Some(&NSColor::controlAccentColor()));
        edit_scope.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
        auto_layout::gives_way(&edit_scope);
        let editor_field = NSTextField::textFieldWithString(ns_string!(""), mtm);
        editor_field.setPlaceholderString(Some(&NSString::from_str(tr!("Glyph to edit"))));
        editor_field.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_GLYPH_FIELD)));
        editor_field.setAccessibilityLabel(Some(&NSString::from_str(tr!("Glyph to edit"))));
        auto_layout::gives_way(&editor_field);
        auto_layout::fixed_width(&editor_field, 110.0);
        // SAFETY: `openEditor:` is implemented by the delegate, which outlives the button.
        let edit_button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Edit")),
                Some(self),
                Some(sel!(openEditor:)),
                mtm,
            )
        };
        edit_button.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_OPEN)));
        let _ = self.ivars().edit_button.set(edit_button.clone());
        let font_row = auto_layout::row_with_ends(
            mtm,
            &[&style_popup, &style_only, &edit_scope],
            &[&editor_field, &edit_button],
        );

        let preview_text =
            NSTextField::textFieldWithString(&NSString::from_str(ids::PREVIEW_DEFAULT_TEXT), mtm);
        preview_text.setPlaceholderString(Some(&NSString::from_str(tr!("Type to preview"))));
        preview_text.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PREVIEW_TEXT)));
        preview_text.setAccessibilityLabel(Some(&NSString::from_str(tr!("Preview text"))));
        // The person's sample text: the widest thing on its row, and never
        // so narrow that a word of it does not show.
        auto_layout::stretch(&preview_text);
        auto_layout::width_between(&preview_text, ids::PREVIEW_TEXT_MIN_WIDTH, None);
        // SAFETY: the delegate implements NSTextFieldDelegate and outlives the field.
        unsafe { preview_text.setDelegate(Some(ProtocolObject::from_ref(self))) };
        // Which features' alternates the line shows: a popover of
        // checkboxes, as `layout --features` takes them. The caption names
        // the ones that are on, and truncates past a few.
        // SAFETY: the delegate implements `showPreviewFeatures:` and outlives the button.
        let features_button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(&ids::preview_features_title(&[], None)),
                Some(self),
                Some(sel!(showPreviewFeatures:)),
                mtm,
            )
        };
        features_button.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
        features_button
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::PREVIEW_FEATURES)));
        features_button.setToolTip(Some(&NSString::from_str(tr!(
            "Show the alternates of a feature in the preview"
        ))));
        auto_layout::gives_way(&features_button);
        auto_layout::width_between(&features_button, 90.0, Some(200.0));
        // Vertical: the line stands as a column, top to bottom, with the
        // font's vertical forms on, as `render text --vertical` sets it.
        // SAFETY: the delegate implements `previewVerticalToggled:` and outlives the box.
        let preview_vertical = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Vertical")),
                Some(self),
                Some(sel!(previewVerticalToggled:)),
                mtm,
            )
        };
        preview_vertical
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::PREVIEW_VERTICAL)));
        preview_vertical.setToolTip(Some(&NSString::from_str(tr!(
            "Set the preview as a column, top to bottom, in a pane at the right"
        ))));
        // Which master the line is drawn with: the font's own style, or one
        // of its masters, as `layout --master` takes it.
        let preview_master = objc2_app_kit::NSPopUpButton::initWithFrame_pullsDown(
            objc2_app_kit::NSPopUpButton::alloc(mtm),
            NSRect::ZERO,
            false,
        );
        preview_master.addItemWithTitle(&NSString::from_str(ids::PREVIEW_DEFAULT_MASTER));
        preview_master.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PREVIEW_MASTER)));
        preview_master.setAccessibilityLabel(Some(&NSString::from_str(tr!("Preview master"))));
        // SAFETY: the delegate implements `previewMasterChanged:` and outlives the button.
        unsafe {
            preview_master.setTarget(Some(self));
            preview_master.setAction(Some(sel!(previewMasterChanged:)));
        }
        auto_layout::gives_way(&preview_master);
        auto_layout::width_between(&preview_master, 100.0, Some(200.0));
        let preview_row = auto_layout::row(
            mtm,
            &[
                &preview_text,
                &features_button,
                &preview_vertical,
                &preview_master,
            ],
        );

        // The line drawn with the font, and the axis sliders in a narrow
        // column to its right. A word drawn under the sliders looked cut off,
        // so the preview stops where they start. Dragging a slider lays out
        // the preview again at the interpolated location. A column moves into
        // a pane at the window's right edge (see `preview_place`).
        let preview_height = crate::preview_place::LINE_HEIGHT;
        let sliders_width = 200.0;
        // A label under the column in its pane: how many of the column's
        // pairs the font's vertical kerning moved, as `render text
        // --vertical` reports them. It wraps in a narrow pane, and it is
        // hidden while the preview shows a line.
        let preview_vertical_pairs = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        preview_vertical_pairs.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(
            objc2_app_kit::NSFont::smallSystemFontSize(),
        )));
        preview_vertical_pairs.setTextColor(Some(&objc2_app_kit::NSColor::secondaryLabelColor()));
        preview_vertical_pairs
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::PREVIEW_VERTICAL_PAIRS)));
        preview_vertical_pairs.setTranslatesAutoresizingMaskIntoConstraints(false);
        preview_vertical_pairs.setHidden(true);
        let preview = PreviewView::new(
            mtm,
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, preview_height)),
        );
        preview.setTranslatesAutoresizingMaskIntoConstraints(false);
        let preview_this = self.retain();
        let axis_sliders = crate::preview::AxisSliders::new(
            mtm,
            NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(sliders_width, preview_height),
            ),
            Box::new(move || preview_this.update_preview()),
        );
        axis_sliders.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PREVIEW_AXES)));
        axis_sliders.setTranslatesAutoresizingMaskIntoConstraints(false);

        // Specimen grid between the preview and the status line, edge to
        // edge, taking the height the window has to spare.
        let overview = GlyphOverview::new(mtm);
        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height / 2.0)),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        let layout = NSCollectionViewFlowLayout::new(mtm);
        layout.setItemSize(NSSize::new(CELL_WIDTH, CELL_HEIGHT));
        layout.setMinimumInteritemSpacing(8.0);
        layout.setMinimumLineSpacing(8.0);
        layout.setSectionInset(NSEdgeInsets {
            top: margin,
            left: margin,
            bottom: margin,
            right: margin,
        });
        let grid = NSCollectionView::initWithFrame(
            NSCollectionView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height / 2.0)),
        );
        grid.setAccessibilityIdentifier(Some(&NSString::from_str(ids::GLYPH_LIST)));
        // A screen reader reads the grid by this name when Tab stops on it.
        grid.setAccessibilityLabel(Some(&NSString::from_str(tr!("Glyphs"))));
        grid.setCollectionViewLayout(Some(&layout));
        grid.setSelectable(true);
        // SAFETY: registering our own item class under a fixed reuse identifier.
        unsafe {
            grid.registerClass_forItemWithIdentifier(
                Some(GlyphItem::class()),
                &NSUserInterfaceItemIdentifier::from_str(GlyphItem::REUSE_ID),
            );
        }
        // The overview object outlives the grid: both are held in ivars for the whole run.
        grid.setDataSource(Some(ProtocolObject::from_ref(&*overview)));
        grid.setDelegate(Some(ProtocolObject::from_ref(self)));
        scroll.setDocumentView(Some(&grid));

        // The window's content is a split view. Its left part holds the rows,
        // the preview strip, the grid and the status line, added in reading
        // order, which Tab follows. The preview is placed by `preview_place`.
        let (split, content) = crate::preview_place::split_content(mtm, &window);
        {
            content.addSubview(&font_row);
            content.addSubview(&preview_row);
            content.addSubview(&axis_sliders);
            content.addSubview(&scroll);
            content.addSubview(&status_row);
            auto_layout::activate(&[
                font_row
                    .topAnchor()
                    .constraintEqualToAnchor_constant(&content.topAnchor(), margin),
                font_row
                    .leadingAnchor()
                    .constraintEqualToAnchor_constant(&content.leadingAnchor(), margin),
                font_row
                    .trailingAnchor()
                    .constraintEqualToAnchor_constant(&content.trailingAnchor(), -margin),
                preview_row
                    .topAnchor()
                    .constraintEqualToAnchor_constant(&font_row.bottomAnchor(), gap),
                preview_row
                    .leadingAnchor()
                    .constraintEqualToAnchor_constant(&content.leadingAnchor(), margin),
                preview_row
                    .trailingAnchor()
                    .constraintEqualToAnchor_constant(&content.trailingAnchor(), -margin),
                axis_sliders
                    .trailingAnchor()
                    .constraintEqualToAnchor_constant(&content.trailingAnchor(), -20.0),
                axis_sliders
                    .widthAnchor()
                    .constraintEqualToConstant(sliders_width),
                scroll
                    .leadingAnchor()
                    .constraintEqualToAnchor(&content.leadingAnchor()),
                scroll
                    .trailingAnchor()
                    .constraintEqualToAnchor(&content.trailingAnchor()),
                // A row of glyphs at least, however short the window.
                scroll
                    .heightAnchor()
                    .constraintGreaterThanOrEqualToConstant(CELL_HEIGHT + 2.0 * margin),
                status_row
                    .topAnchor()
                    .constraintEqualToAnchor_constant(&scroll.bottomAnchor(), margin),
                status_row
                    .leadingAnchor()
                    .constraintEqualToAnchor_constant(&content.leadingAnchor(), margin),
                status_row
                    .trailingAnchor()
                    .constraintEqualToAnchor_constant(&content.trailingAnchor(), -margin),
                status_row
                    .bottomAnchor()
                    .constraintEqualToAnchor_constant(&content.bottomAnchor(), -margin),
            ]);
        }
        let place = crate::preview_place::PreviewPlace::new(
            mtm,
            &window,
            &split,
            &content,
            &preview_row,
            &preview,
            &axis_sliders,
            &scroll,
            &preview_vertical_pairs,
        );
        // The smallest window is the one that the rows need. AppKit works it
        // out from the controls with their current captions, and it is kept
        // as the window's minimum so that a drag stops there.
        place.settle_min_size();
        // Tab moves through the controls in reading order, row by row, and
        // keeps doing so as style controls are hidden or come back.
        window.setAutorecalculatesKeyViewLoop(true);
        window.center();
        // Under test the window is ordered in but never shown (see the
        // transparency above), and the app gives up the front straight away.
        // The driver's keys reach the window without the app being in front.
        give_keyboard(&window);
        hand_back_focus_under_test(self.mtm());

        let _ = self.ivars().window.set(window);
        let _ = self.ivars().axis_sliders.set(axis_sliders);
        let _ = self.ivars().status.set(status);
        let _ = self.ivars().score_label.set(score);
        let _ = self.ivars().last_change.set(last_change);
        let _ = self.ivars().grid.set(grid);
        let _ = self.ivars().overview.set(overview);
        let _ = self.ivars().preview_text.set(preview_text);
        let _ = self.ivars().preview_master.set(preview_master);
        let _ = self.ivars().features_button.set(features_button);
        let _ = self.ivars().preview_vertical.set(preview_vertical);
        let _ = self
            .ivars()
            .preview_vertical_pairs
            .set(preview_vertical_pairs);
        let _ = self.ivars().style_popup.set(style_popup);
        let _ = self.ivars().style_only.set(style_only);
        let _ = self.ivars().edit_scope.set(edit_scope);
        let _ = self.ivars().preview.set(preview);
        let _ = self.ivars().preview_place.set(place);
        let _ = self.ivars().editor_field.set(editor_field);
    }

    /// Font > Apply Suggested Style: what `font suggest --apply` does.
    fn apply_suggestion(&self) {
        let ops = {
            let guard = self.ivars().session.borrow();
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
                    this.set_last_change(tr!("Applied the suggested style"));
                    this.refresh();
                }
                Err(e) => this.set_status(&plain_error(tr!("Could not apply the style"), &e)),
            },
        );
    }

    /// Font > Copy Agent Briefing: what `prompt` prints, onto the clipboard.
    fn copy_briefing(&self) {
        let text = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            let mut text = loveletter_font::briefing(session.font());
            if let Some(score) = self.ivars().last_score.borrow().as_ref() {
                text.push_str(&loveletter_font::score::prompt_section(score));
            }
            text
        };
        let pasteboard = objc2_app_kit::NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        // SAFETY: the pasteboard accepts NSString objects; the string outlives the call.
        let written = unsafe {
            pasteboard.setString_forType(
                &NSString::from_str(&text),
                objc2_app_kit::NSPasteboardTypeString,
            )
        };
        self.set_last_change(if written {
            ids::briefing_copied()
        } else {
            tr!("Could not write to the clipboard")
        });
    }

    /// Whether the open font has a kerning run that `kern auto --off`
    /// would stop: its kerning follows the shapes, or waits for Auto Kern
    /// (`state` in `kern list` is `follows` or `waits`). False when there
    /// is no automatic kerning, when the kerning already stays as it is, or
    /// when no font is open.
    fn kerning_can_stop(&self) -> bool {
        // AppKit asks this from its own menu update, whenever that runs. A
        // session that is busy with a change is not asked, and the item
        // stays off until the next refresh sets it.
        self.ivars().session.try_borrow().is_ok_and(|guard| {
            guard
                .as_ref()
                .is_some_and(|s| s.font().auto_kerning.is_some())
        })
    }

    /// Stop Auto Kern is offered while there is a run to stop. AppKit asks
    /// `validateMenuItem:` when it shows the menu. The item is also set here
    /// on every refresh, so that between two openings of the menu, the
    /// accessibility tree reads the current state.
    fn update_kerning_items(&self) {
        if let Some(item) = self.ivars().stop_kern_item.borrow().as_ref() {
            item.setEnabled(self.kerning_can_stop());
        }
        self.update_join_item();
        self.update_variation_item();
        self.update_vertical_items();
        self.update_one_pen_items();
    }

    /// Whether no kerning is under way: only one runs at a time, in the one sheet.
    fn kerning_idle(&self) -> bool {
        self.ivars().auto_kern_task.borrow().is_none()
            && self.ivars().auto_kern_vertical_task.borrow().is_none()
    }

    /// Whether the open font is set vertically (`vertical` in `font info`).
    fn font_is_vertical(&self) -> bool {
        self.ivars()
            .session
            .try_borrow()
            .is_ok_and(|guard| guard.as_ref().is_some_and(|s| s.font().vertical))
    }

    /// Vertical Text and Proportional Advances are checked as the font
    /// stands (`vertical` and `proportional` in `font info`). Auto Kern
    /// Vertical is offered while the font is set vertically, and otherwise
    /// its tooltip explains why it is grey.
    fn update_vertical_items(&self) {
        let (vertical, proportional) =
            self.ivars()
                .session
                .try_borrow()
                .map_or((false, false), |guard| {
                    guard.as_ref().map_or((false, false), |s| {
                        (s.font().vertical, !s.font().proportional.is_empty())
                    })
                });
        let state = |on: bool| {
            if on {
                objc2_app_kit::NSControlStateValueOn
            } else {
                objc2_app_kit::NSControlStateValueOff
            }
        };
        if let Some(item) = self.ivars().vertical_text_item.borrow().as_ref() {
            item.setState(state(vertical));
        }
        if let Some(item) = self.ivars().proportional_item.borrow().as_ref() {
            item.setState(state(proportional));
        }
        if let Some(item) = self.ivars().auto_kern_vertical_item.borrow().as_ref() {
            item.setEnabled(vertical && self.kerning_idle());
            let tip = if vertical {
                ids::auto_kern_vertical_help()
            } else {
                ids::auto_kern_vertical_reason()
            };
            item.setToolTip(Some(&NSString::from_str(&tip)));
        }
    }

    /// Font > Vertical Text: what `font vertical on` does, or `font
    /// vertical off` while the font is set vertically, as one undo step.
    fn toggle_vertical_text(&self) {
        let op = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            let font = session.font();
            if font.vertical {
                Ok(loveletter_font::vertical::vertical_off_op(font).0)
            } else {
                loveletter_font::vertical::vertical_on_op(font).map(|(op, _)| op)
            }
        };
        let op = match op {
            Ok(Some(op)) => op,
            Ok(None) => {
                self.update_vertical_items();
                return;
            }
            Err(e) => {
                self.set_status(&plain_error(tr!("Could not set the font vertically"), &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            |this, outcome| match outcome {
                Ok(_) => {
                    let (on, forms) =
                        this.ivars()
                            .session
                            .borrow()
                            .as_ref()
                            .map_or((false, 0), |s| {
                                let font = s.font();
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
                            });
                    this.set_last_change(&ids::vertical_text_line(on, forms));
                    this.refresh();
                }
                Err(e) => {
                    this.set_status(&plain_error(tr!("Could not set the font vertically"), &e))
                }
            },
        );
    }

    /// Whether the open font draws every ideograph with one pen
    /// (`one_pen` in `font weight-policy`).
    fn font_draws_one_pen(&self) -> bool {
        self.ivars().session.try_borrow().is_ok_and(|guard| {
            guard
                .as_ref()
                .is_some_and(|s| !s.font().weight_policy.is_even_colour())
        })
    }

    /// How many pen scales the open style still keeps after the font chose
    /// one pen (see `weight_policy::scales_left`).
    fn one_pen_scales_left(&self) -> usize {
        self.ivars().session.try_borrow().map_or(0, |guard| {
            guard
                .as_ref()
                .map_or(0, |s| loveletter_font::weight_policy::scales_left(s.font()))
        })
    }

    /// One Pen for Ideographs is checked as the font stands. Even the
    /// Colour is grey under one pen, and its tooltip then says why.
    fn update_one_pen_items(&self) {
        let one_pen = self.font_draws_one_pen();
        let left = self.one_pen_scales_left();
        if let Some(item) = self.ivars().one_pen_item.borrow().as_ref() {
            // Mixed while the style still keeps pen scales that the choice
            // removes: choosing the item then removes them.
            item.setState(match (one_pen, left) {
                (false, _) => objc2_app_kit::NSControlStateValueOff,
                (true, 0) => objc2_app_kit::NSControlStateValueOn,
                (true, _) => objc2_app_kit::NSControlStateValueMixed,
            });
            let tip = (left > 0).then(|| ids::one_pen_mixed_reason(left));
            item.setToolTip(tip.as_deref().map(NSString::from_str).as_deref());
        }
        if let Some(item) = self.ivars().even_colour_item.borrow().as_ref() {
            item.setEnabled(!one_pen && self.ivars().even_task.borrow().is_none());
            let tip = one_pen.then(ids::even_colour_reason);
            item.setToolTip(tip.as_deref().map(NSString::from_str).as_deref());
        }
    }

    /// Font > One Pen for Ideographs: what `font weight-policy one-pen`
    /// does, or `font weight-policy even-colour` while the font draws its
    /// ideographs with one pen, as one undo step. While the item is mixed
    /// (the style still keeps pen scales), it chooses one pen again. Choosing
    /// one pen also removes the pen scales that this style stored, and the
    /// status line says how many, and how many pens that a person set it
    /// kept.
    fn toggle_one_pen(&self) {
        let choice = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            let font = session.font();
            // A mixed item chooses one pen again, which removes the scales
            // that are left.
            let next = if font.weight_policy.is_even_colour()
                || loveletter_font::weight_policy::scales_left(font) > 0
            {
                loveletter_font::weight_policy::WeightPolicy::OnePen
            } else {
                loveletter_font::weight_policy::WeightPolicy::EvenColour
            };
            loveletter_font::weight_policy::choose(font, next)
        };
        let (cleared, kept) = (choice.cleared.len(), choice.kept.len());
        let Some(op) = choice.op else {
            self.update_one_pen_items();
            return;
        };
        let work = move |session: &mut FamilySession| session.execute(op);
        let then = move |this: &Delegate, outcome: loveletter_font::Result<_>| match outcome {
            Ok(_) => {
                this.set_last_change(&ids::one_pen_line(this.font_draws_one_pen(), cleared, kept));
                this.refresh();
            }
            Err(e) => this.set_status(&plain_error(
                tr!("Could not choose the pen for the ideographs"),
                &e,
            )),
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

    /// Font > Proportional Advances: what `font proportional on` does, or
    /// `font proportional off` while the font has them, as one undo
    /// step.
    fn toggle_proportional(&self) {
        let op = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            let font = session.font();
            if font.proportional.is_empty() {
                loveletter_font::proportional::proportional_on_op(font).map(|(op, _)| op)
            } else {
                Ok(loveletter_font::proportional::proportional_off_op(font).0)
            }
        };
        let op = match op {
            Ok(Some(op)) => op,
            Ok(None) => {
                self.set_status(&ids::no_proportional_line());
                self.update_vertical_items();
                return;
            }
            Err(e) => {
                self.set_status(&plain_error(
                    tr!("Could not change the proportional advances"),
                    &e,
                ));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            |this, outcome| match outcome {
                Ok(_) => {
                    let glyphs = this
                        .ivars()
                        .session
                        .borrow()
                        .as_ref()
                        .map_or(0, |s| s.font().proportional.len());
                    this.set_last_change(&ids::proportional_line(glyphs > 0, glyphs));
                    this.refresh();
                }
                Err(e) => this.set_status(&plain_error(
                    tr!("Could not change the proportional advances"),
                    &e,
                )),
            },
        );
    }

    /// Font > Auto Kern Vertical: what `kern auto --vertical` does, as one
    /// undo step. A session of its own works it out and writes it off the
    /// main thread, while the Auto Kern sheet reports this and offers Cancel.
    fn auto_kern_vertical(&self) {
        if !self.kerning_idle() {
            return;
        }
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        if !self.font_is_vertical() {
            self.set_status(&ids::auto_kern_vertical_reason());
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet =
            crate::auto_kern::AutoKernSheet::titled(self.mtm(), self, tr!("Auto Kern Vertical"));
        begin_sheet(window, &sheet.window);
        *self.ivars().auto_kern_sheet.borrow_mut() = Some(sheet);
        let task = WriteTask::start(place.path().to_path_buf(), move |commit, _| {
            place.kern_vertical(commit)
        });
        *self.ivars().auto_kern_vertical_task.borrow_mut() = Some(task);
        self.menus_follow_work();
        self.update_vertical_items();
    }

    /// The tick: report what Auto Kern Vertical is doing. Once its write is
    /// taken in, report how many column pairs it kerned and kept.
    fn poll_auto_kern_vertical(&self) {
        if let Some(job) = self.ivars().auto_kern_vertical_task.borrow().as_ref()
            && let Some(sheet) = self.ivars().auto_kern_sheet.borrow().as_ref()
        {
            sheet.show_progress(job.task.committed());
        }
        let Some(end) = self.poll_write(&self.ivars().auto_kern_vertical_task) else {
            return;
        };
        self.close_auto_kern_sheet();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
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
        self.update_vertical_items();
        self.after_write();
    }

    /// Natural Variation is checked while the font's letters vary, so the
    /// menu shows the state that `font info` reports as `natural_variation`.
    fn update_variation_item(&self) {
        let varies = self.ivars().session.try_borrow().is_ok_and(|guard| {
            guard
                .as_ref()
                .is_some_and(|s| s.font().natural_variation.is_some())
        });
        if let Some(item) = self.ivars().variation_item.borrow().as_ref() {
            item.setState(if varies {
                objc2_app_kit::NSControlStateValueOn
            } else {
                objc2_app_kit::NSControlStateValueOff
            });
        }
    }

    /// Font > Natural Variation: what `font variants on` does, or `font
    /// variants off` while the letters already vary, as one undo step.
    /// Turning it on first draws every variant off the main thread, in a
    /// sheet that shows the progress. Cancel there leaves the font as it
    /// was. Turning it off takes the variants out at once.
    fn toggle_variation(&self) {
        if self.ivars().variation_task.borrow().is_some() {
            return;
        }
        let font = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            if session.font().natural_variation.is_some() {
                drop(guard);
                self.apply_variation(None);
                return;
            }
            session.font().clone()
        };
        let variation = loveletter_font::natural_variation::NaturalVariation::default();
        // Refused up front (nothing can vary) without a sheet.
        if let Err(e) = loveletter_font::natural_variation::variants_on(&font, variation) {
            self.set_status(&plain_error(tr!("Could not vary the letters"), &e));
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::natural_variation::VariationSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().variation_sheet.borrow_mut() = Some(sheet);
        let progress = std::sync::Arc::new((
            std::sync::atomic::AtomicUsize::new(0),
            std::sync::atomic::AtomicUsize::new(0),
        ));
        let told = progress.clone();
        let task = loveletter_font::BackgroundTask::start(move |cancelled| {
            loveletter_font::natural_variation::draw_ahead(font, variation, cancelled, &|d, t| {
                told.0.store(d, std::sync::atomic::Ordering::Relaxed);
                told.1.store(t, std::sync::atomic::Ordering::Relaxed);
            })
        });
        *self.ivars().variation_task.borrow_mut() = Some((task, progress, variation));
    }

    /// Apply natural variation as asked (`None`: off), as one undo step. The
    /// variants were drawn in advance, so this takes no time.
    fn apply_variation(
        &self,
        variation: Option<loveletter_font::natural_variation::NaturalVariation>,
    ) {
        let varying = {
            let guard = self.ivars().session.borrow();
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
        let failed = |this: &Delegate, e: &Error| {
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
                    this.set_last_change(&ids::varied_line(on, letters));
                    this.refresh();
                }
                Err(e) => failed(this, &e),
            },
        );
    }

    /// The tick: report the drawing's progress; when the drawing is done, apply it.
    fn poll_variation(&self) {
        let polled = match self.ivars().variation_task.borrow().as_ref() {
            Some((task, progress, _)) => {
                if let Some(sheet) = self.ivars().variation_sheet.borrow().as_ref() {
                    sheet.show_progress(
                        progress.0.load(std::sync::atomic::Ordering::Relaxed),
                        progress.1.load(std::sync::atomic::Ordering::Relaxed),
                    );
                }
                task.poll()
            }
            None => return,
        };
        let finished = match polled {
            loveletter_font::Polled::Running => return,
            loveletter_font::Polled::Done(finished) => finished,
            loveletter_font::Polled::Stopped => false,
        };
        let Some((_, _, variation)) = self.ivars().variation_task.borrow_mut().take() else {
            return;
        };
        self.close_variation_sheet();
        if finished {
            self.apply_variation(Some(variation));
        } else {
            self.set_status(&ids::variation_cancelled_line());
        }
    }

    /// Cancel in the Natural Variation sheet: the drawing stops and the
    /// font stays as it was.
    fn cancel_variation(&self) {
        if let Some((task, _, _)) = self.ivars().variation_task.borrow_mut().take() {
            task.cancel();
        }
        self.close_variation_sheet();
        self.set_status(&ids::variation_cancelled_line());
    }

    fn close_variation_sheet(&self) {
        let Some(sheet) = self.ivars().variation_sheet.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Font › Even the Letters: what `font even --letters` does, as one undo
    /// step. Each letter takes the pen scale that brings its stroke weight to
    /// its set's median. The letters are measured and drawn again off the
    /// main thread, in a session of its own, and the status line says so
    /// meanwhile.
    fn even_letters(&self) {
        if self.ivars().session.borrow().is_none() {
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
        let then = |this: &Delegate, outcome: loveletter_font::Result<Option<(usize, usize)>>| {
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

    /// Font > Even the Colour: what `font even` does, as one undo step.
    /// A session of its own measures, sets and writes the pen fractions off
    /// the main thread, in a sheet that shows the progress. Until the font
    /// is being written, Cancel leaves the font as it was. The window follows
    /// the write as it follows any other. On a set of hundreds of ideographs,
    /// drawing them again takes seconds, and the window keeps responding
    /// meanwhile.
    fn even_colour(&self) {
        if self.ivars().even_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::even_colour::EvenColourSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().even_sheet.borrow_mut() = Some(sheet);
        let task = WriteTask::start(place.path().to_path_buf(), move |commit, told| {
            place.even_colour(commit, told)
        });
        *self.ivars().even_task.borrow_mut() = Some(task);
        self.menus_follow_work();
    }

    /// The tick: report the progress of Even the Colour. Once its write is
    /// taken in, report how many pen fractions were set and the spread before
    /// and after, as `font even` does.
    fn poll_even(&self) {
        if let Some(job) = self.ivars().even_task.borrow().as_ref()
            && let Some(sheet) = self.ivars().even_sheet.borrow().as_ref()
        {
            let (done, total) = job.progress();
            sheet.show_progress(done, total, job.task.committed());
        }
        let Some(end) = self.poll_write(&self.ivars().even_task) else {
            return;
        };
        self.close_even_sheet();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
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

    /// Cancel in the Even the Colour sheet: the work stops and the font
    /// stays as it was. Once the font is being written it is too late, and
    /// Cancel is grey; the sheet closes when the write is done.
    fn cancel_even(&self) {
        let called_off = self
            .ivars()
            .even_task
            .borrow()
            .as_ref()
            .is_some_and(|j| j.task.cancel());
        if !called_off {
            return;
        }
        self.ivars().even_task.borrow_mut().take();
        self.menus_follow_work();
        self.close_even_sheet();
        self.set_status(&ids::even_colour_cancelled_line());
    }

    /// The tick checks long work that ends in a write. It returns `None`
    /// while the work runs, or while this window has not taken its write in
    /// yet. (Whoever else reads the font may hold it for a moment; after ten
    /// seconds of that, the window reports what it knows anyway.) Once the
    /// work is over, it returns the outcome, and `slot` is empty again.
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
            .ivars()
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
            let cursor = self.ivars().session.borrow().as_ref().map(|s| s.cursor());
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
            // called off), and the caller reports this on the status line.
            // Whatever reached the font meanwhile is taken in first, or the
            // refresh later in this tick would write the glyph counts over it.
            self.reload_now();
        }
        let job = slot.borrow_mut().take()?;
        Some(
            end.or(job.written.map(WriteEnd::Written))
                .unwrap_or(WriteEnd::Stopped),
        )
    }

    /// Whether long work is writing the font right now, past the point
    /// where Cancel still works: the app must not quit halfway through it.
    fn writing_now(&self) -> bool {
        let ivars = self.ivars();
        ivars
            .join_task
            .borrow()
            .as_ref()
            .is_some_and(|j| j.task.committed())
            || ivars
                .even_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || ivars
                .balance_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || ivars
                .compose_stale_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || ivars
                .compose_han_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || ivars
                .auto_kern_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || ivars
                .auto_kern_vertical_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || ivars
                .pen_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.committed())
            || self.later_edit_running()
    }

    /// Long work began or ended (Join Letters, Even the Colour, Auto Kern),
    /// and the menus must show this at once. AppKit asks `validateMenuItem:`
    /// when it shows a menu, and otherwise only now and then. A press through
    /// the accessibility API (VoiceOver, an agent's driver) uses the answer
    /// from the last time AppKit asked. So Font > Auto Kern, pressed just
    /// after a kerning ended, did nothing, as if that kerning still ran. The
    /// menus are asked again only when the state behind the items changed,
    /// so a tick costs nothing.
    fn menus_follow_work(&self) {
        let ivars = self.ivars();
        let under_way = u8::from(ivars.join_task.borrow().is_some())
            | u8::from(ivars.even_task.borrow().is_some()) << 1
            | u8::from(ivars.auto_kern_task.borrow().is_some()) << 2
            | u8::from(ivars.compose_han_task.borrow().is_some()) << 3
            | u8::from(ivars.auto_kern_vertical_task.borrow().is_some()) << 4
            | u8::from(ivars.balance_task.borrow().is_some()) << 5
            | u8::from(ivars.compose_stale_task.borrow().is_some()) << 6;
        if ivars.work_in_menus.replace(under_way) == under_way {
            return;
        }
        fn update(menu: &NSMenu) {
            menu.update();
            for item in menu.itemArray().iter() {
                if let Some(submenu) = item.submenu() {
                    update(&submenu);
                }
            }
        }
        if let Some(menu) = NSApplication::sharedApplication(self.mtm()).mainMenu() {
            update(&menu);
        }
    }

    /// A write is over: a Quit that waited for it goes ahead, once nothing
    /// else is writing.
    fn after_write(&self) {
        if self.writing_now() {
            return;
        }
        if self.ivars().terminate_later.take() {
            NSApplication::sharedApplication(self.mtm()).replyToApplicationShouldTerminate(true);
        } else if self.ivars().quit_after_write.take() {
            self.quit();
        }
    }

    fn close_even_sheet(&self) {
        let Some(sheet) = self.ivars().even_sheet.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Font > Balance the Set: what `font balance` does, as one undo step.
    /// A session of its own measures, moves and writes the characters off
    /// the main thread, in a sheet that shows the progress. Until the font
    /// is being written, Cancel leaves the font as it was.
    fn balance_set(&self) {
        if self.ivars().balance_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::even_colour::EvenColourSheet::balance(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().balance_sheet.borrow_mut() = Some(sheet);
        let task = WriteTask::start(place.path().to_path_buf(), move |commit, told| {
            place.balance(commit, told)
        });
        *self.ivars().balance_task.borrow_mut() = Some(task);
        self.menus_follow_work();
    }

    /// The tick: report the progress of Balance the Set. Once its write is
    /// taken in, report how many characters it set, and how many stood off
    /// their place before and after, as `font balance` does.
    fn poll_balance(&self) {
        if let Some(job) = self.ivars().balance_task.borrow().as_ref()
            && let Some(sheet) = self.ivars().balance_sheet.borrow().as_ref()
        {
            let (done, total) = job.progress();
            sheet.show_progress(done, total, job.task.committed());
        }
        let Some(end) = self.poll_write(&self.ivars().balance_task) else {
            return;
        };
        self.close_balance_sheet();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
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

    /// Cancel in the Balance the Set sheet: the work stops and the font
    /// stays as it was. Once the font is being written, Cancel is grey.
    fn cancel_balance(&self) {
        let called_off = self
            .ivars()
            .balance_task
            .borrow()
            .as_ref()
            .is_some_and(|j| j.task.cancel());
        if !called_off {
            return;
        }
        self.ivars().balance_task.borrow_mut().take();
        self.menus_follow_work();
        self.close_balance_sheet();
        self.set_status(&ids::balance_cancelled_line());
    }

    fn close_balance_sheet(&self) {
        let Some(sheet) = self.ivars().balance_sheet.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Font > Compose Han…: what `font compose --han` does, in a sheet that
    /// shows what it will compose and from which frequency list.
    fn show_compose_han(&self) {
        if self.ivars().compose_han_sheet.borrow().is_some()
            || self.ivars().compose_han_task.borrow().is_some()
        {
            return;
        }
        let Some(saved) = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .map(|s| s.font().frequency_list.clone())
        else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let shown = saved
            .as_ref()
            .map(|l| (l.name.as_str(), l.characters.chars().count()));
        let sheet = crate::compose_han::ComposeHanSheet::new(self.mtm(), self, shown);
        begin_sheet(window, &sheet.window);
        *self.ivars().compose_han_sheet.borrow_mut() = Some(sheet);
    }

    /// The list the sheet shows, read again from the font.
    fn follow_compose_han_frequency(&self) {
        let saved = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().frequency_list.clone());
        if let Some(sheet) = self.ivars().compose_han_sheet.borrow().as_ref() {
            sheet.show_frequency(
                saved
                    .as_ref()
                    .map(|l| (l.name.as_str(), l.characters.chars().count())),
            );
        }
    }

    /// Choose… in the Compose Han sheet: picks a file of one character per
    /// line, most frequent first, and puts it in the path field.
    fn choose_compose_han_frequency(&self) {
        let Some(sheet) = self.ivars().compose_han_sheet.borrow().clone() else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setPrompt(Some(&NSString::from_str(tr!("Choose"))));
        panel.setMessage(Some(&NSString::from_str(tr!(
            "Choose the frequency list to save with the font"
        ))));
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            sheet.set_frequency_path(std::path::Path::new(&path.to_string()));
        }
    }

    /// Save with Font (`save`) or Use Built-in: `font coverage
    /// --save-frequency <file>` or `--clear-frequency`, each an undo step
    /// of its own.
    fn save_compose_han_frequency(&self, save: bool) {
        let Some(sheet) = self.ivars().compose_han_sheet.borrow().clone() else {
            return;
        };
        let failed = |this: &Delegate, e: &Error| {
            this.set_status(&plain_error(tr!("Could not save the frequency list"), e));
        };
        let list = if save {
            let typed = sheet.frequency_path();
            match loveletter_font::han_frequency::read_frequency_file(std::path::Path::new(&typed))
            {
                Ok(list) => {
                    Some(loveletter_font::han_frequency::SavedFrequencyList::from_list(&list))
                }
                Err(e) => {
                    failed(self, &e);
                    return;
                }
            }
        } else {
            None
        };
        let line = match &list {
            Some(l) => trf!("Saved the frequency list {} with the font", l.name),
            None => tr!("The font is judged on the built-in lists again").to_owned(),
        };
        let op = loveletter_font::ops::Op::SetFrequencyList { list };
        self.edit(
            move |session| session.execute(op).map(|_| ()),
            move |this, outcome| match outcome {
                Ok(()) => {
                    this.set_last_change(&line);
                    this.follow_compose_han_frequency();
                }
                Err(e) => failed(this, &e),
            },
        );
    }

    /// Font > Lay Out Stale Han Characters: what `glyph compose --stale`
    /// does, as one undo step. A session of its own lays the characters out
    /// and writes them off the main thread, in a sheet that shows how many
    /// are done. Until the font is being written, Cancel leaves the font as
    /// it was.
    fn compose_stale(&self) {
        if self.ivars().compose_stale_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::even_colour::EvenColourSheet::compose_stale(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().compose_stale_sheet.borrow_mut() = Some(sheet);
        let task = WriteTask::start(place.path().to_path_buf(), move |commit, told| {
            place.compose_stale(commit, told)
        });
        *self.ivars().compose_stale_task.borrow_mut() = Some(task);
        self.menus_follow_work();
    }

    /// The tick: report how many stale characters are laid out. Once the
    /// write is taken in, report what was laid out, as `glyph compose
    /// --stale` counts it.
    fn poll_compose_stale(&self) {
        if let Some(job) = self.ivars().compose_stale_task.borrow().as_ref()
            && let Some(sheet) = self.ivars().compose_stale_sheet.borrow().as_ref()
        {
            let (done, total) = job.progress();
            sheet.show_progress(done, total, job.task.committed());
        }
        let Some(end) = self.poll_write(&self.ivars().compose_stale_task) else {
            return;
        };
        self.close_compose_stale_sheet();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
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

    /// Cancel in the Lay Out Stale Han Characters sheet: the work stops and
    /// the font stays as it was. Once the font is being written, Cancel is
    /// grey.
    fn cancel_compose_stale(&self) {
        let called_off = self
            .ivars()
            .compose_stale_task
            .borrow()
            .as_ref()
            .is_some_and(|j| j.task.cancel());
        if !called_off {
            return;
        }
        self.ivars().compose_stale_task.borrow_mut().take();
        self.menus_follow_work();
        self.close_compose_stale_sheet();
        self.set_status(&ids::compose_stale_cancelled_line());
    }

    fn close_compose_stale_sheet(&self) {
        let Some(sheet) = self.ivars().compose_stale_sheet.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Compose in the Compose Han sheet: a session of its own works out the
    /// characters exactly as `font compose --han` does, and writes them off
    /// the main thread as one undo step. The sheet reports this and offers
    /// Cancel until the font is being written.
    fn compose_han(&self) {
        if self.ivars().compose_han_task.borrow().is_some() {
            return;
        }
        let Some(sheet) = self.ivars().compose_han_sheet.borrow().clone() else {
            return;
        };
        let request = match sheet.request() {
            Ok(request) => request,
            Err(_) => {
                sheet.follow();
                return;
            }
        };
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        sheet.start_working();
        let task = WriteTask::start(place.path().to_path_buf(), move |commit, _| {
            let mut session = place.open()?;
            session.execute_worked_out_or_nothing(
                |font| loveletter_font::han_missing::compose_requested(font, &request),
                commit,
            )
        });
        *self.ivars().compose_han_task.borrow_mut() = Some(task);
        self.menus_follow_work();
    }

    /// The tick: it follows the sheet's fields and reports what the composing
    /// is doing. Once the write is taken in, it reports what was composed,
    /// counted as `font compose` counts it.
    fn poll_compose_han(&self) {
        if let Some(sheet) = self.ivars().compose_han_sheet.borrow().as_ref() {
            match self.ivars().compose_han_task.borrow().as_ref() {
                Some(job) => sheet.show_progress(job.task.committed()),
                None => sheet.follow(),
            }
        }
        let Some(end) = self.poll_write(&self.ivars().compose_han_task) else {
            return;
        };
        self.close_compose_han_sheet();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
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

    /// Cancel in the Compose Han sheet: before Compose, it closes the sheet.
    /// While the work runs, it calls the work off and the font stays as it
    /// was. Once the font is being written it is too late, and Cancel is grey.
    fn cancel_compose_han(&self) {
        let running = self.ivars().compose_han_task.borrow().is_some();
        if running {
            let called_off = self
                .ivars()
                .compose_han_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.cancel());
            if !called_off {
                return;
            }
            self.ivars().compose_han_task.borrow_mut().take();
            self.menus_follow_work();
            self.set_status(&ids::compose_han_cancelled_line());
        }
        self.close_compose_han_sheet();
    }

    fn close_compose_han_sheet(&self) {
        let Some(sheet) = self.ivars().compose_han_sheet.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Join Letters is checked while the font's letters join, so the menu
    /// shows the state that `font info` reports as `joined`.
    fn update_join_item(&self) {
        let joined = self.ivars().session.try_borrow().is_ok_and(|guard| {
            guard
                .as_ref()
                .is_some_and(|s| loveletter_font::cursive::is_joined(s.font()))
        });
        if let Some(item) = self.ivars().join_item.borrow().as_ref() {
            item.setState(if joined {
                objc2_app_kit::NSControlStateValueOn
            } else {
                objc2_app_kit::NSControlStateValueOff
            });
        }
    }

    /// Font > Join Letters: what `font join on` does, or `font join off`
    /// while the letters already join, as one undo step. Working out the
    /// forms takes seconds, and as long again in each other style of the
    /// family, which joins its own letters. So a session of its own runs it
    /// off the main thread, as an agent's command would, while a sheet
    /// reports what it is doing and offers Cancel. The window follows the
    /// write as it follows any other, and Undo takes it back.
    ///
    /// Before the letters join, a sheet shows how ready they are (`font join
    /// readiness`) and offers Convert to Cursive (`font join convert`) first.
    /// Some fonts have joined forms that an older Loveletter drew
    /// (`joins.stale` in `font info`), or forms that a person edited by hand
    /// (`kept_by_hand`). On those, the menu item would set the letters apart,
    /// though the person may want the forms drawn again. Redrawing the
    /// person's forms too takes `font join on --redraw`, which no other item
    /// offers. So the item asks one question instead, whichever of the two
    /// cases applies.
    fn toggle_joining(&self) {
        if self.ivars().join_task.borrow().is_some()
            || self.ivars().join_readiness.borrow().is_some()
        {
            return;
        }
        // Score the font as it is on disk, so that an agent's change from a
        // moment ago counts. Each step of the press is timed under
        // `LOVELETTER_TIMING`, so a slow press shows which step was slow.
        use loveletter_font::timing::{timed, timed_sized};
        timed(
            "join letters press: take in other processes' changes",
            || self.reload_now(),
        );
        let (readiness, stale, by_hand) = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            let font = session.font();
            let joined = loveletter_font::cursive::is_joined(font);
            let by_hand = if joined {
                timed("join letters press: forms kept by hand", || {
                    loveletter_font::cursive::forms_kept_by_hand(font).len()
                })
            } else {
                0
            };
            let readiness = timed_sized(
                "join letters press: readiness",
                || (!joined).then(|| loveletter_font::join_readiness::readiness(font)),
                |r| match r {
                    Some(r) => format!("{} ends", r.ends),
                    None => "joined already".to_owned(),
                },
            );
            (
                readiness,
                loveletter_font::JoinState::of(font).stale(),
                by_hand,
            )
        };
        if stale {
            self.ask_about_stale_joins(by_hand);
            return;
        }
        if by_hand > 0 {
            self.ask_about_hand_forms(by_hand);
            return;
        }
        let Some(readiness) = readiness else {
            self.start_joining();
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = timed("join letters press: readiness sheet", || {
            let sheet = crate::join_letters::JoinReadinessSheet::new(self.mtm(), self, &readiness);
            begin_sheet(window, &sheet.window);
            sheet
        });
        *self.ivars().join_readiness.borrow_mut() = Some(sheet);
    }

    /// The question that Join Letters asks on a font whose joined forms are
    /// stale. The answers are: draw them again (`font join on`, which keeps
    /// the `kept_by_hand` forms that the person edited by hand), set the
    /// letters apart (`font join off`), or leave the font as it is. When
    /// forms were edited by hand, the same question offers Draw Yours Too
    /// (`font join on --redraw`), so the person is never asked about them twice.
    fn ask_about_stale_joins(&self, kept_by_hand: usize) {
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let this = self.retain();
        let mut buttons = vec![crate::alert::Button {
            caption: tr!("Draw Again"),
            id: ids::JOIN_STALE_DRAW_AGAIN,
        }];
        if kept_by_hand > 0 {
            buttons.push(crate::alert::Button {
                caption: tr!("Draw Yours Too"),
                id: ids::JOIN_STALE_DRAW_HAND_TOO,
            });
        }
        buttons.extend([
            crate::alert::Button {
                caption: tr!("Set Apart"),
                id: ids::JOIN_STALE_SET_APART,
            },
            crate::alert::Button {
                caption: tr!("Cancel"),
                id: ids::JOIN_STALE_CANCEL,
            },
        ]);
        // The answers, in the order of the buttons: on, and whether to draw
        // the hand-edited forms too. Cancel is the one past the end.
        let mut answers = vec![(true, false)];
        if kept_by_hand > 0 {
            answers.push((true, true));
        }
        answers.push((false, false));
        crate::alert::show(
            self.mtm(),
            window,
            &crate::alert::Alert {
                id: ids::JOIN_STALE_ALERT,
                title: &ids::joins_stale_alert_title(),
                detail: &ids::joins_stale_alert_detail(kept_by_hand),
                buttons: &buttons,
                critical: false,
            },
            move |answer| {
                if let Some((on, redraw)) = answers.get(answer) {
                    this.begin_joining(*on, *redraw);
                }
            },
        );
    }

    /// The question that Join Letters asks on a joined font with forms that a
    /// person edited by hand (`kept_by_hand` of them), where it would
    /// otherwise set the letters apart. The answers are: draw every form
    /// again, the person's too (`font join on --redraw`); set the letters
    /// apart (`font join off`); or leave the font as it is. `--redraw` is the
    /// only way to draw a hand-edited form again, short of setting the
    /// letters apart and joining them again.
    fn ask_about_hand_forms(&self, kept_by_hand: usize) {
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let this = self.retain();
        crate::alert::show(
            self.mtm(),
            window,
            &crate::alert::Alert {
                id: ids::JOIN_HAND_ALERT,
                title: &ids::join_hand_alert_title(kept_by_hand),
                detail: &ids::join_hand_alert_detail(),
                buttons: &[
                    crate::alert::Button {
                        caption: tr!("Draw Again"),
                        id: ids::JOIN_HAND_DRAW_AGAIN,
                    },
                    crate::alert::Button {
                        caption: tr!("Set Apart"),
                        id: ids::JOIN_HAND_SET_APART,
                    },
                    crate::alert::Button {
                        caption: tr!("Cancel"),
                        id: ids::JOIN_HAND_CANCEL,
                    },
                ],
                critical: false,
            },
            move |answer| match answer {
                0 => this.begin_joining(true, true),
                1 => this.begin_joining(false, false),
                _ => {}
            },
        );
    }

    fn close_join_readiness(&self) {
        let Some(sheet) = self.ivars().join_readiness.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Convert to Cursive in the Join Letters sheet: what `font join
    /// convert` does, as one undo step. The sheet then shows how ready the
    /// font is now, and the last-change line shows what changed.
    fn convert_to_cursive(&self) {
        let converted = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::join_readiness::convert(session.font(), false)
        };
        let failed = |this: &Delegate, e: &Error| {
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
                    if let Some(sheet) = this.ivars().join_readiness.borrow().as_ref() {
                        sheet.show(&c.after);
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

    /// Join the letters where they stand apart, or set them apart where
    /// they join, depending on which way the menu item works now.
    fn start_joining(&self) {
        let on = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            !loveletter_font::cursive::is_joined(session.font())
        };
        self.begin_joining(on, false);
    }

    /// Join (or set apart) the letters off the main thread, while the sheet
    /// reports what it is doing. Like `font join on`, the joining reads the
    /// capitals in words and keeps the forms that a person edited by hand.
    /// `redraw` asks for those forms to be drawn again too (`font join on
    /// --redraw`).
    fn begin_joining(&self, on: bool, redraw: bool) {
        if self.ivars().join_task.borrow().is_some() {
            return;
        }
        let (place, others) = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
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
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::join_letters::JoinLettersSheet::new(self.mtm(), self, on);
        begin_sheet(window, &sheet.window);
        *self.ivars().join_sheet.borrow_mut() = Some(sheet);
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
        *self.ivars().join_task.borrow_mut() = Some(JoinTask {
            task,
            on,
            others,
            written: None,
            waited: 0,
        });
        self.menus_follow_work();
    }

    /// The tick: report what Join Letters is doing. Once it is done, follow
    /// what it wrote, and report how many letters join and in which other styles.
    fn poll_joining(&self) {
        let polled = match self.ivars().join_task.borrow().as_ref() {
            Some(join) if join.written.is_some() => None,
            Some(join) => {
                let writing = join.task.committed();
                if let Some(sheet) = self.ivars().join_sheet.borrow().as_ref() {
                    let others: &[String] = if writing { &join.others } else { &[] };
                    sheet.show_progress(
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
                if let Some(join) = self.ivars().join_task.borrow_mut().as_mut() {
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
        let Some(join) = self.ivars().join_task.borrow_mut().take() else {
            return;
        };
        self.close_join_sheet();
        match (join.written, outcome) {
            (Some(worked), _) => {
                if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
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
                self.set_status(&plain_error(tr!("Could not join the letters"), &e));
            }
            (None, _) => self.set_status(&ids::joining_cancelled_line()),
        }
        self.after_write();
    }

    /// Whether this window has taken in the join that its own session wrote:
    /// its position in the history reached the join's. Whoever else reads the
    /// font may hold it for a moment. So the window looks again on the next
    /// tick rather than report "joined" over a font that it does not show yet
    /// (and have the reload then report it again in other words). After ten
    /// seconds of that, the window reports what it knows anyway.
    fn took_in_join(&self) -> bool {
        self.reload_now();
        let reached = self
            .ivars()
            .join_task
            .borrow()
            .as_ref()
            .is_some_and(|join| {
                join.written.as_ref().is_some_and(|w| {
                    self.ivars()
                        .session
                        .borrow()
                        .as_ref()
                        .is_some_and(|s| s.cursor() >= w.cursor)
                })
            });
        let mut task = self.ivars().join_task.borrow_mut();
        let Some(join) = task.as_mut() else {
            return true;
        };
        join.waited = join.waited.saturating_add(1);
        reached || join.waited > 20
    }

    /// Cancel in the Join Letters sheet: the work stops and the font stays
    /// as it was. Once the font is being written it is too late, and Cancel
    /// is grey; the sheet closes when the write is done.
    fn cancel_joining(&self) {
        let called_off = self
            .ivars()
            .join_task
            .borrow()
            .as_ref()
            .is_some_and(|j| j.task.cancel());
        if !called_off {
            return;
        }
        self.ivars().join_task.borrow_mut().take();
        self.menus_follow_work();
        self.close_join_sheet();
        self.set_status(&ids::joining_cancelled_line());
    }

    fn close_join_sheet(&self) {
        let Some(sheet) = self.ivars().join_sheet.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Quit: every sheet closes first, and the work behind it is called off
    /// (Join Check's reading, a join not yet writing), because AppKit does
    /// not terminate while a sheet is up. A join that is already writing
    /// finishes first. Its sheet reports this, and the app quits once the
    /// join is done (see `poll_joining`).
    fn quit(&self) {
        if let Some(sheet) = self.ivars().join_check.borrow().as_ref() {
            sheet.cancel_legibility();
        }
        // Each task is asked to stop: one that is not yet writing is called off.
        let writing = [
            self.ivars()
                .join_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.ivars()
                .even_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.ivars()
                .balance_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.ivars()
                .compose_stale_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.ivars()
                .compose_han_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.ivars()
                .auto_kern_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.ivars()
                .auto_kern_vertical_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            self.ivars()
                .pen_task
                .borrow()
                .as_ref()
                .is_some_and(|j| !j.task.cancel()),
            // An edit of this window being written off the main thread is
            // taken in first; the edits queued behind it go with it.
            self.later_edit_running(),
        ];
        if writing.contains(&true) {
            self.ivars().quit_after_write.set(true);
            return;
        }
        self.ivars().join_task.borrow_mut().take();
        self.ivars().even_task.borrow_mut().take();
        self.ivars().balance_task.borrow_mut().take();
        self.ivars().compose_stale_task.borrow_mut().take();
        self.ivars().compose_han_task.borrow_mut().take();
        self.ivars().auto_kern_task.borrow_mut().take();
        self.ivars().auto_kern_vertical_task.borrow_mut().take();
        self.ivars().pen_task.borrow_mut().take();
        let app = NSApplication::sharedApplication(self.mtm());
        for window in app.windows().iter() {
            if let Some(sheet) = window.attachedSheet() {
                window.endSheet(&sheet);
                sheet.orderOut(None);
            }
        }
        app.terminate(None);
    }

    /// Font > Stop Auto Kern: what `kern auto --off` does, as one undo step.
    /// The kerning stops following the shapes, and the table stays as it is.
    fn stop_auto_kern(&self) {
        match self.ivars().session.borrow().as_ref() {
            Some(session) if session.font().auto_kerning.is_some() => {}
            Some(_) => return,
            None => {
                self.set_status(tr!("Open or create a font first."));
                return;
            }
        }
        self.edit(
            |session| session.execute(Op::SetAutoKerning { run: None }),
            |this, outcome| match outcome {
                Ok(_) => {
                    this.set_last_change(&ids::auto_kern_stopped_line());
                    this.refresh();
                }
                Err(e) => this.set_status(&plain_error(tr!("Could not stop Auto Kern"), &e)),
            },
        );
    }

    /// Font > Auto Kern: what `kern auto` does, as one undo step. With
    /// `words`, it is Font > Auto Kern from Words: what `kern auto --words`
    /// does, also as one undo step. There, the frequent pairs of the font's
    /// scripts settle the sidebearings, and then only the pairs found in
    /// words are kerned. A session of its own works out the pairs and writes
    /// them off the main thread, while a sheet reports this and offers Cancel.
    /// On a font of hundreds of ideographs that takes seconds, and the window
    /// keeps responding meanwhile. The window follows the write as it follows
    /// any other.
    fn auto_kern(&self, words: bool) {
        if self.ivars().auto_kern_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let title = if words {
            tr!("Auto Kern from Words")
        } else {
            tr!("Auto Kern")
        };
        let sheet = crate::auto_kern::AutoKernSheet::titled(self.mtm(), self, title);
        begin_sheet(window, &sheet.window);
        *self.ivars().auto_kern_sheet.borrow_mut() = Some(sheet);
        let task = WriteTask::start(place.path().to_path_buf(), move |commit, _| {
            place.kern(words, commit)
        });
        *self.ivars().auto_kern_task.borrow_mut() = Some(task);
        self.menus_follow_work();
    }

    /// The tick: report what Auto Kern is doing. Once its write is taken in,
    /// report how many pairs it kerned, kept and left out, as `kern auto` (or
    /// `kern auto --words`) does.
    fn poll_auto_kern(&self) {
        if let Some(job) = self.ivars().auto_kern_task.borrow().as_ref()
            && let Some(sheet) = self.ivars().auto_kern_sheet.borrow().as_ref()
        {
            sheet.show_progress(job.task.committed());
        }
        let Some(end) = self.poll_write(&self.ivars().auto_kern_task) else {
            return;
        };
        self.close_auto_kern_sheet();
        match end {
            WriteEnd::Written(worked) => {
                if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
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
                self.set_status(&with_part(
                    ids::nothing_to_kern_line(left_out),
                    &self.other_styles_not_kerned(),
                ));
            }
            WriteEnd::Failed(e) => self.set_status(&plain_error(tr!("Could not kern"), &e)),
            WriteEnd::Elsewhere(font) => {
                self.set_status(&ids::written_elsewhere_line(&font_label(&font)))
            }
            WriteEnd::Stopped => self.set_status(&ids::auto_kern_cancelled_line()),
        }
        self.after_write();
    }

    /// Cancel in the Auto Kern sheet: the work stops and the font stays as
    /// it was. Once the font is being written it is too late, and Cancel is
    /// grey; the sheet closes when the write is done.
    fn cancel_auto_kern(&self) {
        let vertical = self.ivars().auto_kern_vertical_task.borrow().is_some();
        let called_off = if vertical {
            self.ivars()
                .auto_kern_vertical_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.cancel())
        } else {
            self.ivars()
                .auto_kern_task
                .borrow()
                .as_ref()
                .is_some_and(|j| j.task.cancel())
        };
        if !called_off {
            return;
        }
        self.ivars().auto_kern_task.borrow_mut().take();
        self.ivars().auto_kern_vertical_task.borrow_mut().take();
        self.update_vertical_items();
        self.menus_follow_work();
        self.close_auto_kern_sheet();
        self.set_status(&ids::auto_kern_cancelled_line());
    }

    fn close_auto_kern_sheet(&self) {
        let Some(sheet) = self.ivars().auto_kern_sheet.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Open (or bring forward) the editor on the glyph called `name`. A name
    /// that is not in the font yet is created first, so the person can draw it.
    fn open_editor(&self, name: &str) {
        let missing = match self.ivars().session.borrow().as_ref() {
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
        // The glyph is added first, and the editor opens once it is in.
        let added = Op::AddGlyph {
            name: name.to_owned(),
            unicodes: Vec::new(),
            advance: 500.0,
        };
        let name = name.to_owned();
        self.edit(
            move |session| session.execute(added),
            move |this, outcome| match outcome {
                Ok(_) => this.show_editor_on(&name),
                Err(e) => this.set_status(&plain_error(tr!("Could not add the glyph"), &e)),
            },
        );
    }

    /// The editor on the glyph called `name`, which is in the font.
    fn show_editor_on(&self, name: &str) {
        let mtm = self.mtm();
        self.refresh();
        if self.ivars().editor.borrow().is_none() {
            let this = self.retain();
            let editor = EditorWindow::new(mtm, &this);
            editor.window.center();
            *self.ivars().editor.borrow_mut() = Some(editor);
        }
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        {
            let guard = self.ivars().session.borrow();
            if let Some(session) = guard.as_ref()
                && let Ok(glyph) = session.font().glyph(name)
            {
                editor.show_glyph(session.font(), glyph);
            }
        }
        editor.set_status(tr!("Press a point, then use the arrow keys, or drag it."));
        // Like the main window, it is key even under test, so that a keystroke can reach it.
        give_keyboard(&editor.window);
        hand_back_focus_under_test(self.mtm());
        editor.window.makeFirstResponder(Some(&editor.view));
        // Now that it is on screen, fill the family controls with the glyph
        // (the refresh above ran before the editor was showing).
        self.refresh_editor();
        self.reveal_in_grid(name);
    }

    /// Scroll the main window's grid to the glyph's cell, so that the cell
    /// of the glyph being edited is in view. The accessibility tree holds
    /// only the cells on screen, so this also puts the cell there.
    fn reveal_in_grid(&self, name: &str) {
        self.scroll_grid_to(
            name,
            NSCollectionViewScrollPosition::NearestHorizontalEdge
                | NSCollectionViewScrollPosition::NearestVerticalEdge,
        );
    }

    /// Show the glyphs that a change added, from `first` on. The first one's
    /// row goes to the top of the grid, so that the glyphs after it are in
    /// view too. Scrolled to the nearest edge instead, the first glyph of a
    /// group that ends a row sits at the bottom, with the rest out of view.
    fn reveal_group_in_grid(&self, first: &str) {
        self.scroll_grid_to(first, NSCollectionViewScrollPosition::Top);
    }

    fn scroll_grid_to(&self, name: &str, position: NSCollectionViewScrollPosition) {
        let Some(grid) = self.ivars().grid.get() else {
            return;
        };
        let Some(index) = self
            .ivars()
            .cells
            .borrow()
            .iter()
            .position(|c| c.name == name)
        else {
            return;
        };
        let Ok(item) = NSInteger::try_from(index) else {
            return;
        };
        // A refresh has just reloaded the grid. Its items have no position
        // until it is laid out, and a scroll to an item with no position does
        // nothing (Undo put a glyph back and the grid stayed where it was).
        grid.layoutSubtreeIfNeeded();
        if let Some(layout) = grid.collectionViewLayout() {
            layout.prepareLayout();
        }
        let path = NSIndexPath::indexPathForItem_inSection(item, 0);
        let paths = NSSet::from_retained_slice(&[path]);
        grid.scrollToItemsAtIndexPaths_scrollPosition(&paths, position);
    }

    /// After any change: the editor shows the glyph as it now is, or closes
    /// if the glyph is gone.
    fn refresh_editor(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        if !editor.window.isVisible() {
            return;
        }
        let Some(name) = editor.view.glyph_name() else {
            return;
        };
        let guard = self.ivars().session.borrow();
        match guard
            .as_ref()
            .and_then(|s| s.font().glyph(&name).ok().map(|g| (s.font(), g)))
        {
            Some((font, glyph)) => {
                editor.show_glyph(font, glyph);
                if let Some(session) = guard.as_ref() {
                    editor.show_family(
                        session.styles().len() > 1,
                        session.overridden().contains(&name),
                        session.only(),
                    );
                }
            }
            None => editor.window.orderOut(None),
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

    /// Add Stroke: adds a stem at the glyph's centre with an id that nobody
    /// has. Then its first handle is selected, so that the arrow keys move it
    /// at once. This is `glyph add-stroke` from the CLI.
    fn editor_add_stroke(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.view.glyph_name() else {
            return;
        };
        let (mut strokes, x_height, advance, baked) = {
            let guard = self.ivars().session.borrow();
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
        if let Some(editor) = self.ivars().editor.borrow().clone() {
            editor.view.select_stroke(&id);
            editor.set_status(tr!("A new stem at the centre: drag it, or use the arrows."));
        }
    }

    /// Delete Stroke: removes the selected handle's stroke, and the outline
    /// is derived again without it. This is `glyph delete-stroke` from the CLI.
    fn editor_delete_stroke(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.view.glyph_name() else {
            return;
        };
        let Some(stroke) = editor.view.selected_stroke() else {
            editor.set_status(tr!("Press a point on the stroke to delete first."));
            return;
        };
        let strokes = {
            let guard = self.ivars().session.borrow();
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
        editor.view.select(None);
        self.editor_execute(Op::SetStrokes {
            glyph: name,
            strokes,
        });
    }

    /// The Joins menu: set whether the letter joins the next one, as `glyph
    /// join` does (the joins are drawn again with it, in one undo step).
    fn editor_join_choice(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.view.glyph_name() else {
            return;
        };
        let index = editor.join.indexOfSelectedItem();
        let Some(choice) = usize::try_from(index)
            .ok()
            .and_then(|i| ids::JOIN_CHOICES.get(i).copied())
        else {
            return;
        };
        let op = {
            let guard = self.ivars().session.borrow();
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
    fn editor_apex_choice(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.view.glyph_name() else {
            return;
        };
        let Some(apex) = usize::try_from(editor.apex.indexOfSelectedItem())
            .ok()
            .and_then(|i| ids::APEX_CHOICES.get(i).copied())
        else {
            return;
        };
        let unchanged = {
            let guard = self.ivars().session.borrow();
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
    fn editor_role_choice(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let (Some(name), Some(stroke)) = (editor.view.glyph_name(), editor.view.selected_stroke())
        else {
            return;
        };
        let Some(role) = usize::try_from(editor.role.indexOfSelectedItem())
            .ok()
            .and_then(|i| loveletter_font::StrokeRole::ALL.get(i).copied())
        else {
            return;
        };
        let op = {
            let guard = self.ivars().session.borrow();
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
    fn editor_end_choice(&self) {
        use loveletter_font::stroke_end::{EndChoice, end_of_handle, set_end_op};
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let (Some(name), Some(handle)) = (editor.view.glyph_name(), editor.view.selected_handle())
        else {
            return;
        };
        let index = editor.end.indexOfSelectedItem();
        let Some(choice) = usize::try_from(index)
            .ok()
            .and_then(|i| EndChoice::ALL.get(i).copied())
        else {
            return;
        };
        let op = {
            let guard = self.ivars().session.borrow();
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

    fn editor_execute(&self, op: Op) {
        self.editor_execute_built(tr!("Could not change the glyph"), |_| Ok(op));
    }

    pub fn editor_status(&self, text: &str) {
        if let Some(editor) = self.ivars().editor.borrow().as_ref() {
            editor.set_status(text);
            // The selection moved (or an edit was refused), so the End row
            // updates to the selected handle. This is skipped while the session
            // is being changed; the refresh after the change fills the row.
            if let Ok(guard) = self.ivars().session.try_borrow()
                && let Some(session) = guard.as_ref()
                && let Some(glyph) = editor
                    .view
                    .glyph_name()
                    .and_then(|n| session.font().glyph(&n).ok())
            {
                editor.show_end(session.font(), glyph);
            }
        }
    }

    /// Previous or Next: open the glyph `delta` places along the grid's
    /// order (wrapping at the ends), and put its name in the main window's
    /// field, so that the two never disagree.
    pub fn editor_step_glyph(&self, delta: isize) {
        let current = self
            .ivars()
            .editor
            .borrow()
            .as_ref()
            .and_then(|e| e.view.glyph_name());
        let next = {
            let guard = self.ivars().session.borrow();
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
        if let Some(field) = self.ivars().editor_field.get() {
            field.setStringValue(&NSString::from_str(&next));
        }
        self.open_editor(&next);
    }

    /// Apply Pen: the fields become the glyph's own pen.
    fn editor_apply_pen(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.view.glyph_name() else {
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

    /// Follow font style: drop the glyph's own pen, or give it a pen from the style.
    /// Set in the pen panel: the share of the style's pen that the glyph is
    /// drawn with, as `glyph set-pen-scale` sets it. An empty field draws it
    /// with the whole pen again.
    fn editor_pen_share(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.view.glyph_name() else {
            return;
        };
        let text = editor.pen_share.stringValue().to_string();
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

    fn editor_follow_style(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.view.glyph_name() else {
            return;
        };
        let pen = if editor.follows_style() {
            None
        } else {
            self.ivars().session.borrow().as_ref().and_then(|s| {
                let font = s.font();
                font.glyph(&name).ok().map(|g| font.following_pen(g))
            })
        };
        self.editor_execute(Op::SetGlyphPen { glyph: name, pen });
    }

    /// "Cyrillic uses this pen": when on, the glyph's script takes the
    /// panel's pen and the glyph follows it (`font set-script-style`, one
    /// undo step). When off, the script follows the font style again
    /// (`font clear-script-style`).
    /// "This style only": when on, the open style keeps the editor's next
    /// edits to itself, as `--only` does. When off, skeleton edits reach the family.
    fn editor_style_only(&self) {
        let only = self
            .ivars()
            .editor
            .borrow()
            .as_ref()
            .is_some_and(|e| e.style_only_on());
        self.set_scope_only(only);
    }

    /// "This style only" in the main window: the same scope as the editor's
    /// checkbox, so that a person who edits from menus can change it there.
    fn main_style_only(&self) {
        let only = self
            .ivars()
            .style_only
            .get()
            .is_some_and(|b| b.state() == objc2_app_kit::NSControlStateValueOn);
        self.set_scope_only(only);
    }

    /// One scope for every edit; both checkboxes and the caption show it.
    fn set_scope_only(&self, only: bool) {
        if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
            session.set_only(only);
        }
        self.refresh();
    }

    /// Match Family: draw the editor's glyph the family's way again in the
    /// open style, as `glyph match-family` does; the edit changes this style alone.
    fn editor_match_family(&self) {
        let Some(name) = self
            .ivars()
            .editor
            .borrow()
            .as_ref()
            .and_then(|e| e.view.glyph_name())
        else {
            return;
        };
        let op = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            session
                .first_style()
                .ok_or_else(|| {
                    Error::new(
                        loveletter_font::ErrorCode::Validation,
                        "say which style to bring back to the family",
                    )
                })
                .and_then(|first| {
                    loveletter_font::family::match_family(&first, session.font(), &name)
                })
        };
        let failed = |this: &Delegate, e: &Error| {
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

    fn editor_script_style(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.view.glyph_name() else {
            return;
        };
        let on = editor.script_style_on();
        let pen = if on {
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
            let guard = self.ivars().session.borrow();
            let Some(font) = guard.as_ref().map(|s| s.font()) else {
                return;
            };
            loveletter_font::script_style_op(font, &name, pen)
        };
        match op {
            Ok(op) => self.editor_execute(op),
            Err(e) => self.editor_status(&plain_error(tr!("Could not change the glyph"), &e)),
        }
    }

    /// Bake or unbake the glyph: whichever it is not now.
    fn editor_bake(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.view.glyph_name() else {
            return;
        };
        let baked = self
            .ivars()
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

    /// Extract Strokes: strokes are recovered from the baked outline and
    /// drive the glyph again, with the outline kept underneath as the
    /// reference. This is `glyph extract-strokes --keep-reference` from the
    /// CLI, as one undo step. The status reports how faithfully the pen
    /// derives the original again, so that the eye and the number agree.
    fn editor_extract_strokes(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.view.glyph_name() else {
            return;
        };
        let extracted = {
            let guard = self.ivars().session.borrow();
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

    /// Set Ligature: the typed comma list becomes what the glyph stands in
    /// for, and an empty list makes it an ordinary glyph again. "Whole word
    /// only" is applied with it, as `glyph set-ligature --whole-word` does.
    fn editor_set_ligature(&self) {
        let Some(editor) = self.ivars().editor.borrow().clone() else {
            return;
        };
        let Some(name) = editor.view.glyph_name() else {
            return;
        };
        let text = editor.ligature_field.stringValue().to_string();
        let components: Vec<String> = text
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        let whole_word = editor.ligature_whole_word_on();
        let kind = {
            let guard = self.ivars().session.borrow();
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

    /// Lay the preview text out with the open font and draw it. Without a
    /// font the canvas is empty and reports `layout:-`.
    fn update_preview(&self) {
        let Some(preview) = self.ivars().preview.get() else {
            return;
        };
        let text = self
            .ivars()
            .preview_text
            .get()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        *self.ivars().previewed_text.borrow_mut() = text.clone();
        let master = self.selected_master();
        let (on, language) = self.preview_features_on();
        let guard = self.ivars().session.borrow();
        match guard.as_ref() {
            Some(session) => {
                // Axis sliders take priority over the master popup only after
                // the person has dragged one. Until then they mirror the axes,
                // and the named master (or the font's own style) draws the preview.
                let drawn = match self.ivars().axis_sliders.get() {
                    Some(sliders) if sliders.touched() => {
                        loveletter_font::interpolate(session.font(), &sliders.location())
                    }
                    _ => loveletter_font::drawn_as(session.font(), &master),
                }
                .unwrap_or_else(|_| session.font().clone());
                let font = &drawn;
                // The features ticked in the popover that the font still has
                // alternates for: the button's caption names them.
                let shipped = loveletter_font::alternates::features(session.font());
                let on: Vec<loveletter_font::AlternateFeature> = on
                    .into_iter()
                    .filter(|f| shipped.iter().any(|s| s.tag == f.tag()))
                    .collect();
                let language = language.filter(|l| {
                    shipped
                        .iter()
                        .any(|s| s.language.as_deref() == Some(l.as_str()))
                });
                if let Some(button) = self.ivars().features_button.get() {
                    button.setTitle(&NSString::from_str(&ids::preview_features_title(
                        &on,
                        language.as_deref(),
                    )));
                }
                // Vertical: a column, as `render text --vertical` sets it.
                let caption = self.ivars().preview_vertical_pairs.get();
                let (scene, value) = if self.preview_vertical_on() {
                    let columns = break_columns(font, &text, None, &on, language.as_deref());
                    let scene = column_scene(
                        font,
                        &columns,
                        natural_line_height(font),
                        None,
                        &SceneOptions::SHAPE,
                    )
                    .ok()
                    .map(|(scene, _)| scene);
                    // The vertical kerns that the column applies, named and
                    // counted as `render text --vertical` names and counts them.
                    let pairs: usize = columns
                        .iter()
                        .map(|c| loveletter_font::vertical_kerning::column_pairs(font, c))
                        .sum();
                    if let Some(caption) = caption {
                        caption
                            .setStringValue(&NSString::from_str(&ids::column_pairs_caption(pairs)));
                        caption.setHidden(false);
                    }
                    (
                        scene,
                        ids::preview_column_value(&columns_sha(font, &columns)),
                    )
                } else {
                    if let Some(caption) = caption {
                        caption.setHidden(true);
                    }
                    let layout =
                        loveletter_font::layout_text_in(font, &text, &on, language.as_deref());
                    (
                        text_scene(font, &layout, &SceneOptions::SHAPE).ok(),
                        ids::preview_value(&layout_sha(font, &layout)),
                    )
                };
                preview.show(scene, &value);
            }
            None => {
                if let Some(button) = self.ivars().features_button.get() {
                    button.setTitle(&NSString::from_str(&ids::preview_features_title(&[], None)));
                }
                preview.set_scene(None, "-");
            }
        }
    }

    /// Every half second: notice what other processes did to the font, and
    /// catch preview text that was set from outside the field editor
    /// (accessibility, scripts), which posts no delegate notification.
    fn on_tick(&self) {
        if let Some(place) = self.ivars().preview_place.get() {
            place.keep_dragged_width();
        }
        self.show_pending_carry();
        self.follow_language();
        self.poll_export();
        self.follow_pairs_sheet();
        self.poll_references();
        self.poll_web_specimen();
        self.poll_release_web();
        self.poll_print_sample();
        self.poll_score();
        self.poll_check();
        self.poll_fix();
        self.poll_release();
        self.poll_compare_chars();
        self.poll_compare_text();
        self.poll_reading();
        self.poll_proof();
        self.poll_boxes();
        self.poll_import();
        self.poll_add_style();
        self.poll_variation();
        self.poll_even();
        self.poll_balance();
        self.poll_compose_stale();
        self.poll_compose_han();
        self.poll_auto_kern();
        self.poll_auto_kern_vertical();
        self.poll_joining();
        self.poll_voice_fit();
        self.poll_pen_advice();
        self.poll_pen_write();
        self.poll_later_edits();
        // Long work that just ended is offered again in the menus.
        self.menus_follow_work();
        self.follow_rebuild();
        self.poll_notes_sheet();
        self.poll_command_sheet();
        self.keep_noted_window_frame(false);
        if let Some(sheet) = self.ivars().join_check.borrow().as_ref() {
            sheet.poll_legibility();
        }
        let hint_check = self.ivars().hint_check.borrow().clone();
        if let Some(sheet) = hint_check {
            sheet.poll(self.mtm(), self);
        }
        self.reload_now();
        self.follow_kerning_check_field();
        self.follow_kern_sheet_fields();
        // Text or a size typed (or set through accessibility) since the
        // rows were last set.
        self.set_compare_text_rows(false);
        self.follow_voice_fields();
        if let Some(editor) = self.ivars().editor.borrow().clone() {
            editor.poll_review();
            editor.poll_legibility();
            editor.view.follow_context_field();
        }
        self.follow_alternate_sheet();
        let current = self
            .ivars()
            .preview_text
            .get()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        if current != *self.ivars().previewed_text.borrow() {
            self.update_preview();
        }
    }

    /// File > Export…: ask where the font goes and as what. Proposes
    /// `<Family>-<Style>.ttf` next to the source.
    fn show_export_sheet(&self) {
        if self.ivars().export.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let proposed = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font to export it."));
                return;
            };
            let font = session.font();
            session.store().root().join(format!(
                "{}-{}.ttf",
                font.info.family.replace(' ', ""),
                font.info.style_name.replace(' ', "")
            ))
        };
        let sheet = ExportSheet::new(self.mtm(), self, &proposed);
        begin_sheet(window, &sheet.window);
        *self.ivars().export.borrow_mut() = Some(sheet);
    }

    /// File > Import Letters from a Picture…: the picture window, with the
    /// commands that read it. Built once, then brought forward.
    fn show_boxes_window(&self) {
        let mtm = self.mtm();
        if self.ivars().boxes.borrow().is_none() {
            let this = self.retain();
            let window = BoxesWindow::new(mtm, self, &this);
            window.window.center();
            give_keyboard(&window.window);
            hand_back_focus_under_test(self.mtm());
            *self.ivars().boxes.borrow_mut() = Some(window);
        } else if let Some(window) = self.ivars().boxes.borrow().as_ref() {
            give_keyboard(&window.window);
            hand_back_focus_under_test(self.mtm());
        }
    }

    /// Where the picture window's commands act: the open font, under the
    /// window's own actor.
    fn boxes_place(&self) -> Option<loveletter_format::SessionPlace> {
        self.ivars().session.borrow().as_ref().map(|s| s.place())
    }

    /// Something to tell the picture window, if it is up.
    fn say_boxes(&self, text: &str) {
        if let Some(window) = self.ivars().boxes.borrow().as_ref() {
            window.say(text);
        }
    }

    /// The canvas says its boxes changed: show the selected box's letter.
    pub fn boxes_changed(&self) {
        if let Some(window) = self.ivars().boxes.borrow().as_ref() {
            window.boxes_changed();
        }
    }

    /// Run a command line job for the picture window off the main thread,
    /// and let the tick collect it, because reading a page takes a moment.
    /// Meanwhile the window shows `line` and Cancel. The job handles a Cancel
    /// itself. Only the job knows whether its command can still be stopped
    /// (not while the font is being saved), and what became of it.
    fn start_boxes_job(
        &self,
        line: &str,
        job: impl FnOnce(&std::sync::atomic::AtomicBool) -> std::result::Result<String, String>
        + Send
        + 'static,
    ) {
        // One job at a time: the buttons are grey meanwhile, but a key is not.
        if self.ivars().boxes_job.borrow().is_some() {
            return;
        }
        let task = loveletter_font::BackgroundTask::start_answering(job);
        *self.ivars().boxes_job.borrow_mut() = Some(task);
        if let Some(window) = self.ivars().boxes.borrow().as_ref() {
            window.show_working(line);
        }
    }

    /// Cancel in the picture window: the job is asked to stop, and the tick
    /// collects its answer, which reports whether it could.
    fn cancel_boxes_job(&self) {
        if let Some(task) = self.ivars().boxes_job.borrow().as_ref() {
            task.cancel();
            if let Some(window) = self.ivars().boxes.borrow().as_ref() {
                window.show_stopping();
            }
        }
    }

    /// The tick's work for the picture window: collect a finished job.
    fn poll_boxes(&self) {
        let polled = match self.ivars().boxes_job.borrow().as_ref() {
            Some(task) => task.poll(),
            None => return,
        };
        let result = match polled {
            loveletter_font::Polled::Running => return,
            loveletter_font::Polled::Done(result) => result,
            loveletter_font::Polled::Stopped => {
                Err(tr!("the command stopped without a reply").to_string())
            }
        };
        *self.ivars().boxes_job.borrow_mut() = None;
        match result {
            Ok(message) => {
                // A finished job may have written boxes: show them.
                let file = self
                    .ivars()
                    .boxes
                    .borrow()
                    .as_ref()
                    .and_then(|w| w.boxes_file());
                if let Some(file) = file
                    && file.is_file()
                    && let Ok((picture, boxes)) = read_boxes_file(&file)
                    && let Some(window) = self.ivars().boxes.borrow().as_ref()
                    && window.open_picture(&picture).is_ok()
                {
                    window.canvas.set_boxes(boxes);
                }
                // The ink stays shown across the window's other work.
                if let Some(window) = self.ivars().boxes.borrow().as_ref() {
                    window.follow_ink();
                }
                self.finish_boxes(&message);
                self.reload_now();
            }
            Err(message) => {
                if let Some(window) = self.ivars().boxes.borrow().as_ref() {
                    window.follow_ink();
                }
                self.finish_boxes(&message);
            }
        }
    }

    /// The job is over: the picture window's progress is removed, and the
    /// status reports what became of the job.
    fn finish_boxes(&self, message: &str) {
        if let Some(window) = self.ivars().boxes.borrow().as_ref() {
            window.show_done(message);
        }
    }

    fn close_export_sheet(&self) {
        let Some(sheet) = self.ivars().export.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Choose…: the platform's save panel fills the path field.
    fn choose_export_path(&self) {
        let Some(sheet) = self.ivars().export.borrow().clone() else {
            return;
        };
        let panel = NSSavePanel::savePanel(self.mtm());
        let current = sheet.path();
        if let Some(name) = current.file_name() {
            panel.setNameFieldStringValue(&NSString::from_str(&name.to_string_lossy()));
        }
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            sheet.set_path(&PathBuf::from(path.to_string()));
        }
    }

    /// Export: exactly what `loveletter font build --out <path>` does, on a
    /// background thread so that the window keeps responding. A refusal stays
    /// in the sheet with its reason. On success, the last-change line reports
    /// what was written.
    /// Notice what other processes did to the font, and show it. The tick
    /// does this every half second. An export does it first, so that it never
    /// builds a font that the disk has already moved past.
    fn reload_now(&self) {
        let reloaded = {
            let mut guard = self.ivars().session.borrow_mut();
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
                // The style shown was taken out of the family (an agent's
                // `font remove-style`): the first style is shown instead.
                let left = self
                    .ivars()
                    .session
                    .borrow()
                    .as_ref()
                    .filter(|s| !s.listed())
                    .and_then(|s| Some((s.store().designspace_path()?.to_path_buf(), s.style())));
                match left {
                    Some((path, style)) if self.open_style(&path, None).is_ok() => {
                        self.set_last_change(&trf!("Removed the style {}", style));
                    }
                    _ => self.set_status(&plain_error(tr!("Could not reload the font"), &e)),
                }
            }
        }
    }

    fn run_export(&self) {
        let Some(sheet) = self.ivars().export.borrow().clone() else {
            return;
        };
        if self.ivars().export_pending.borrow().is_some() {
            return;
        }
        self.reload_now();
        let out = sheet.path();
        if out.as_os_str().is_empty() {
            sheet.show_error(tr!("Say where to write the font."));
            return;
        }
        let Ok(budget) = loveletter_compile::size_budget::parse_size(&sheet.budget()) else {
            sheet.show_error(tr!("The size budget must be a size, such as 500 KB."));
            return;
        };
        // The menu shows the format that the path names: that is the format written.
        sheet.show_format_of_path();
        let job = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let root = session.store().root().to_path_buf();
            let source = session.store().build_path().to_path_buf();
            let font = session.font().clone();
            let variable = sheet.variable();
            move || {
                loveletter_compile::export::export(&font, &root, &source, &out, variable, budget)
            }
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        *self.ivars().export_pending.borrow_mut() = Some(rx);
        sheet.set_busy(true);
    }

    /// The tick's work for an export: collect the result when it is in.
    fn poll_export(&self) {
        let result = match self.ivars().export_pending.borrow().as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(Error::new(
                    loveletter_font::ErrorCode::Internal,
                    tr!("the export stopped without a result"),
                ))),
            },
            None => None,
        };
        let Some(built) = result else {
            return;
        };
        *self.ivars().export_pending.borrow_mut() = None;
        let Some(sheet) = self.ivars().export.borrow().clone() else {
            return;
        };
        sheet.set_busy(false);
        match built {
            Ok(exported) => {
                let (built, size, installed) =
                    (&exported.built, &exported.size, &exported.installed);
                let name = built
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let cause = size.cause.as_deref().and_then(|cause| {
                    let f = size.features.iter().find(|f| f.feature == cause)?;
                    Some((f.feature.as_str(), f.bytes, f.glyphs, f.share))
                });
                let mut said = ids::export_said(
                    &name,
                    exported.web.map(|_| (built.bytes, exported.truetype_bytes)),
                    size.bytes,
                    size.budget,
                    size.over_budget,
                    cause,
                );
                if let Some(first) = installed.first() {
                    said = format!(
                        "{said} {}",
                        ids::export_installed_older_line(
                            &first.family,
                            &first.style,
                            &first.path,
                            &first.version,
                            first.built.as_deref(),
                            installed.len() - 1,
                        )
                    );
                }
                // When the font is over the budget, or an older installed copy
                // shadows it, the sheet stays up with the warning, so that the
                // person reads it where they are looking. Otherwise the sheet
                // closes and the status line reports the size.
                if size.over_budget || !installed.is_empty() {
                    sheet.show_size(&said, true);
                } else {
                    self.close_export_sheet();
                    self.set_status(&said);
                }
                self.set_last_change(&if built.axes > 0 {
                    ids::export_variable_line(built.glyph_count, built.axes, &name)
                } else {
                    ids::export_line(built.glyph_count, &name)
                });
            }
            Err(e) => sheet.show_error(&plain_error(tr!("Could not export the font"), &e)),
        }
    }

    /// File > Print Sample Page…: draw the pages that `print sample` sets,
    /// in lines and in columns, off the main thread, for the paper of the
    /// print settings. The tick then opens the print dialog with them.
    fn print_sample_page(&self) {
        if self.ivars().print_pending.borrow().is_some() || self.ivars().printing.borrow().is_some()
        {
            return;
        }
        self.reload_now();
        let job = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font to print its sample page."));
                return;
            };
            let source = std::sync::Arc::new(crate::print_sample::Source {
                store: session.store().clone(),
                font: session.font().clone(),
            });
            let size = objc2_app_kit::NSPrintInfo::sharedPrintInfo().paperSize();
            let paper = loveletter_render::Paper::of_points(size.width, size.height);
            move || crate::print_sample::prepare(source, paper)
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        *self.ivars().print_pending.borrow_mut() = Some(rx);
        self.set_status(tr!("Preparing the sample page\u{2026}"));
    }

    /// The tick's work for Print Sample Page: once the pages are drawn, open
    /// the print dialog on the window with them.
    fn poll_print_sample(&self) {
        let reported = match self.ivars().printer_check.borrow().as_ref() {
            Some((printer, rx)) => match rx.try_recv() {
                Ok(state) => Some((printer.clone(), state)),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some((printer.clone(), None)),
            },
            None => None,
        };
        if let Some((printer, state)) = reported {
            *self.ivars().printer_check.borrow_mut() = None;
            let troubles: Vec<String> = state
                .iter()
                .flat_map(|s| s.troubles())
                .map(loveletter_ui_text::message)
                .collect();
            if !troubles.is_empty() {
                self.set_status(&ids::print_sample_waits(&printer, &troubles));
            }
        }
        // The dialog is up: follow the paper that the person chooses in it.
        if let Some(accessory) = self.ivars().printing.borrow().as_ref() {
            accessory.follow_paper();
        }
        let result = match self.ivars().print_pending.borrow().as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(Error::new(
                    loveletter_font::ErrorCode::Internal,
                    tr!("the sample page stopped without a result"),
                ))),
            },
            None => None,
        };
        let Some(prepared) = result else {
            return;
        };
        *self.ivars().print_pending.borrow_mut() = None;
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(e) => {
                self.set_status(&plain_error(tr!("Could not prepare the sample page"), &e));
                return;
            }
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        self.set_status("");
        let mtm = self.mtm();
        let info = objc2_app_kit::NSPrintInfo::sharedPrintInfo();
        // The pages carry their own margins, drawn on the whole sheet.
        info.setTopMargin(0.0);
        info.setBottomMargin(0.0);
        info.setLeftMargin(0.0);
        info.setRightMargin(0.0);
        info.setHorizontallyCentered(false);
        info.setVerticallyCentered(false);
        let title = prepared.title.clone();
        let pages = crate::print_sample::SamplePageView::new(mtm, &prepared.paper);
        let accessory = crate::print_sample::SampleAccessory::new(mtm, prepared, pages.clone());
        let operation =
            objc2_app_kit::NSPrintOperation::printOperationWithView_printInfo(&pages, &info);
        operation.setJobTitle(Some(&NSString::from_str(&title)));
        let panel = operation.printPanel();
        panel.setOptions(
            panel.options()
                | objc2_app_kit::NSPrintPanelOptions::ShowsPreview
                | objc2_app_kit::NSPrintPanelOptions::ShowsCopies
                | objc2_app_kit::NSPrintPanelOptions::ShowsPageRange,
        );
        // SAFETY: `SampleAccessory` implements NSPrintPanelAccessorizing.
        unsafe { panel.addAccessoryController(&accessory) };
        *self.ivars().printing.borrow_mut() = Some(accessory);
        // SAFETY: `samplePrintDidRun:success:contextInfo:` is implemented by
        // this delegate, which outlives the dialog; no context is passed.
        unsafe {
            operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                window,
                Some(self),
                Some(sel!(samplePrintDidRun:success:contextInfo:)),
                std::ptr::null_mut(),
            );
        }
    }

    /// The print dialog closed: say whether the pages went to the printer.
    fn sample_print_done(&self, success: bool, printer: &str) {
        let Some(accessory) = self.ivars().printing.borrow_mut().take() else {
            return;
        };
        if success {
            self.set_last_change(&ids::print_sample_line(accessory.page_count()));
            // A printer that is out of paper takes the job and waits: ask
            // CUPS what it reports, as `print sample --printer` does.
            let (tx, rx) = std::sync::mpsc::channel();
            let name = printer.to_owned();
            std::thread::spawn(move || {
                let _ = tx.send(loveletter_render::printer_state(&name));
            });
            *self.ivars().printer_check.borrow_mut() = Some((printer.to_owned(), rx));
        } else {
            self.set_status(tr!("Printing was cancelled."));
        }
    }

    /// File > Sample Page Phrases…: the font's own phrases, one per line,
    /// with the built-in ones that the page sets while the list is empty.
    fn show_sample_phrases_sheet(&self) {
        if self.ivars().sample_phrases.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let (own, built_in) = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font to give it phrases."));
                return;
            };
            let font = session.font();
            let built_in: Vec<String> = loveletter_font::sample_page::built_in_phrases(font, false)
                .0
                .into_iter()
                .map(|p| p.text)
                .collect();
            (font.sample_phrases.clone(), built_in)
        };
        let sheet = SamplePhrasesSheet::new(self.mtm(), self, &own, &built_in);
        begin_sheet(window, &sheet.window);
        *self.ivars().sample_phrases.borrow_mut() = Some(sheet);
    }

    fn close_sample_phrases_sheet(&self) {
        let Some(sheet) = self.ivars().sample_phrases.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Save: what `print phrases --set` does, as one undo step carried to
    /// the family. The same phrases change nothing.
    fn save_sample_phrases(&self) {
        let Some(sheet) = self.ivars().sample_phrases.borrow().clone() else {
            return;
        };
        let phrases = sheet.phrases();
        let op = match self.ivars().session.borrow().as_ref() {
            Some(session) => loveletter_font::sample_page::set_phrases_op(session.font(), &phrases),
            None => return,
        };
        let op = match op {
            Ok(Some(op)) => op,
            Ok(None) => {
                self.close_sample_phrases_sheet();
                return;
            }
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not keep the phrases"), &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_sample_phrases_sheet();
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not keep the phrases"), &e)),
            },
        );
    }

    /// File > Release for the Web…: the sheet that runs `font release-web`.
    /// It proposes `<family>-web` beside the source, and ticks the languages
    /// that the font draws.
    fn show_release_web_sheet(&self) {
        if self.ivars().release_web.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font to export it."));
                return;
            };
            let font = session.font();
            let proposed =
                crate::release_web::proposed_folder(session.store().root(), &font.info.family);
            crate::release_web::ReleaseWebSheet::new(self.mtm(), self, font, &proposed)
        };
        begin_sheet(window, &sheet.window);
        *self.ivars().release_web.borrow_mut() = Some(sheet);
    }

    fn close_release_web_sheet(&self) {
        let Some(sheet) = self.ivars().release_web.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Choose…: the platform's open panel picks the folder to write into,
    /// or (`pages`) the site's folder or page to read characters from.
    fn choose_release_web_folder(&self, pages: bool) {
        if self.ivars().release_web.borrow().is_none() {
            return;
        }
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseDirectories(true);
        panel.setCanChooseFiles(pages);
        panel.setCanCreateDirectories(!pages);
        panel.setPrompt(Some(&NSString::from_str(tr!("Choose"))));
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
            && let Some(sheet) = self.ivars().release_web.borrow().as_ref()
        {
            let path = PathBuf::from(path.to_string());
            if pages {
                sheet.set_pages(&path);
            } else {
                sheet.set_path(&path);
            }
        }
    }

    /// Release: exactly what `loveletter font release-web` does, off the main
    /// thread, so that the window keeps responding.
    fn run_release_web(&self) {
        let running = self
            .ivars()
            .release_web
            .borrow()
            .as_ref()
            .is_none_or(|s| s.running());
        if running {
            return;
        }
        self.reload_now();
        let job = {
            let guard = self.ivars().session.borrow();
            guard
                .as_ref()
                .map(|session| (session.store().clone(), session.font().clone()))
        };
        if let (Some((store, font)), Some(sheet)) =
            (job, self.ivars().release_web.borrow().as_ref())
        {
            sheet.start(store, font);
        }
    }

    /// Cancel stops a running release; with none running (or once it is
    /// written: Done), it closes the sheet.
    fn cancel_release_web(&self) {
        let stopped = self
            .ivars()
            .release_web
            .borrow()
            .as_ref()
            .is_some_and(|s| s.stop());
        if !stopped {
            self.close_release_web_sheet();
        }
    }

    /// The tick's work for the web release: its progress, and its reply once
    /// it is written, which the last-change line names.
    fn poll_release_web(&self) {
        let written = {
            let guard = self.ivars().release_web.borrow();
            let Some(sheet) = guard.as_ref() else {
                return;
            };
            if !sheet.running() {
                sheet.follow_inputs();
            }
            sheet.poll()
        };
        if let Some(Ok(reply)) = written {
            let name = std::path::Path::new(&reply.dir)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.set_last_change(&ids::web_release::last_change_line(&name));
        }
    }

    /// File > Export Web Specimen…: ask which folder the specimen goes in.
    /// Proposes `<Family>-<Style>-web` next to the source.
    fn show_web_specimen_sheet(&self) {
        if self.ivars().web_specimen.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let (proposed, styles) = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font to export it."));
                return;
            };
            let font = session.font();
            let mut styles: Vec<String> = session.styles().into_iter().map(|s| s.name).collect();
            if styles.is_empty() {
                styles.push(font.info.style_name.clone());
            }
            (
                crate::web_specimen::proposed_folder(
                    session.store().root(),
                    &font.info.family,
                    &font.info.style_name,
                ),
                styles,
            )
        };
        let sheet = WebSpecimenSheet::new(self.mtm(), self, &proposed, styles);
        begin_sheet(window, &sheet.window);
        *self.ivars().web_specimen.borrow_mut() = Some(sheet);
    }

    fn close_web_specimen_sheet(&self) {
        let Some(sheet) = self.ivars().web_specimen.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Choose…: the platform's open panel picks (or makes) the folder.
    fn choose_web_specimen_path(&self) {
        let Some(sheet) = self.ivars().web_specimen.borrow().clone() else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseDirectories(true);
        panel.setCanChooseFiles(false);
        panel.setCanCreateDirectories(true);
        panel.setPrompt(Some(&NSString::from_str(tr!("Choose"))));
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            sheet.set_path(&PathBuf::from(path.to_string()));
        }
    }

    /// Export: exactly what `loveletter font specimen --web <folder>` does,
    /// on a background thread so that the window keeps responding. A refusal
    /// stays in the sheet with its reason.
    fn run_web_specimen(&self) {
        let Some(sheet) = self.ivars().web_specimen.borrow().clone() else {
            return;
        };
        if self.ivars().web_specimen_pending.borrow().is_some() {
            return;
        }
        self.reload_now();
        let out = sheet.path();
        if out.as_os_str().is_empty() {
            sheet.show_error(tr!("Say which folder to write the specimen into."));
            return;
        }
        let job = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let store = session.store().clone();
            let font = session.font().clone();
            let style = sheet.style();
            move || {
                loveletter_compile::web_specimen::write_specimen(
                    &store,
                    &font,
                    style.as_deref(),
                    &out,
                )
            }
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        *self.ivars().web_specimen_pending.borrow_mut() = Some(rx);
        sheet.set_busy(true);
    }

    /// The tick's work for a web specimen: when it is written, report where on
    /// the last-change line and offer to show it in Finder.
    fn poll_web_specimen(&self) {
        let result = match self.ivars().web_specimen_pending.borrow().as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(Error::new(
                    loveletter_font::ErrorCode::Internal,
                    tr!("the export stopped without a result"),
                ))),
            },
            None => None,
        };
        let Some(written) = result else {
            return;
        };
        *self.ivars().web_specimen_pending.borrow_mut() = None;
        let Some(sheet) = self.ivars().web_specimen.borrow().clone() else {
            return;
        };
        sheet.set_busy(false);
        let specimen = match written {
            Ok(specimen) => specimen,
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not export the web specimen"), &e));
                return;
            }
        };
        self.close_web_specimen_sheet();
        let name = specimen
            .dir()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.set_last_change(&ids::web_specimen_line(&name));
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let page = specimen.page().display().to_string();
        crate::alert::show(
            self.mtm(),
            window,
            &crate::alert::Alert {
                id: ids::WEB_SPECIMEN_DONE,
                title: tr!("Web specimen written"),
                detail: &trf!(
                    "Open {} in a browser to see the font as readers will. The page warns when its CSS spaces joined letters apart.",
                    page
                ),
                buttons: &[
                    crate::alert::Button {
                        caption: tr!("Show in Finder"),
                        id: ids::WEB_SPECIMEN_REVEAL,
                    },
                    crate::alert::Button {
                        caption: tr!("OK"),
                        id: ids::WEB_SPECIMEN_OK,
                    },
                ],
                critical: false,
            },
            move |answer| {
                if answer == 0 {
                    let url = NSURL::fileURLWithPath(&NSString::from_str(&page));
                    objc2_app_kit::NSWorkspace::sharedWorkspace()
                        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
                }
            },
        );
    }

    /// The text being typed in: the field editor (or text view) that holds
    /// the keyboard in the key window. With no key window (the app under a
    /// blackbox test), it is the one in the window that the keyboard was given to.
    fn typing_text_view(&self) -> Option<Retained<objc2_app_kit::NSTextView>> {
        let mtm = self.mtm();
        let window = NSApplication::sharedApplication(mtm)
            .keyWindow()
            .or_else(|| keyboard_window_under_test(mtm))?;
        window
            .firstResponder()?
            .downcast::<objc2_app_kit::NSTextView>()
            .ok()
    }

    /// Typing done before the font's latest change no longer counts as
    /// current typing. Once the font changes (here, by an agent, or by undo
    /// itself), ⌘Z goes to the font, not back to a field that was left
    /// earlier. The windows' own undo managers hold nothing but typing; the
    /// font's changes are kept in its history. A field's typing is kept in its
    /// text view's manager, which is not the window's, so both are cleared.
    fn forget_typing(&self) {
        let mtm = self.mtm();
        for window in NSApplication::sharedApplication(mtm).windows() {
            if let Some(manager) = window.undoManager() {
                manager.removeAllActions();
            }
            let typing = window
                .firstResponder()
                .and_then(|r| r.downcast::<objc2_app_kit::NSTextView>().ok())
                .and_then(|text| text.undoManager());
            if let Some(manager) = typing {
                manager.removeAllActions();
            }
        }
    }

    /// The undo manager of the text being typed in, while it has typing to
    /// undo (or redo). ⌘Z in a text field undoes the typing first, and only
    /// then the font's changes, which the item names as before.
    fn typing_undo_manager(&self, undo: bool) -> Option<Retained<objc2_foundation::NSUndoManager>> {
        self.typing_text_view()?
            .undoManager()
            .filter(|m| if undo { m.canUndo() } else { m.canRedo() })
    }

    /// Edit's own items. Undo and Redo name the current typing the way the
    /// text system names it ("Undo Typing"), or else the font's change. A
    /// text action that reached the delegate is offered only while text is
    /// being typed in a window that is not key (see `cut:`). `None` for
    /// every other item.
    fn validate_edit_item(&self, item: &NSMenuItem) -> Option<bool> {
        let undo = item.action() == Some(sel!(undoChange:));
        if undo || item.action() == Some(sel!(redoChange:)) {
            if let Some(manager) = self.typing_undo_manager(undo) {
                item.setTitle(&*if undo {
                    manager.undoMenuItemTitle()
                } else {
                    manager.redoMenuItemTitle()
                });
                return Some(true);
            }
            self.update_history_items();
            return Some(if undo {
                self.ivars().undo_target.get().is_some()
            } else {
                self.ivars().redo_target.get().is_some()
            });
        }
        if text_actions().iter().any(|a| item.action() == Some(*a)) {
            return Some(self.typing_text_view().is_some());
        }
        None
    }

    /// Pass a text action that reached the delegate on to the text being
    /// typed in. This happens once only: the text view handles it, or nothing does.
    fn pass_to_typing(&self, action: objc2::runtime::Sel, sender: Option<&AnyObject>) {
        if PASSING_TEXT_ACTION.with(|p| p.replace(true)) {
            return;
        }
        if let Some(text) = self.typing_text_view() {
            // SAFETY: every text action takes its sender, any object or nil.
            let _ = unsafe { text.tryToPerform_with(action, sender) };
        }
        PASSING_TEXT_ACTION.with(|p| p.set(false));
    }

    /// Edit > Undo or Redo: exactly the change that the item names, in the
    /// same history that `loveletter undo --id` and `redo --id` walk. When
    /// another actor changed the font after the item was named, nothing is
    /// undone. The status line reports this, and the item is renamed to the
    /// change that is on top now.
    fn step_history(&self, undo: bool) {
        let target = if undo {
            self.ivars().undo_target.get()
        } else {
            self.ivars().redo_target.get()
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
                    // A family-wide change was undone in the other styles too:
                    // the line names them, as `undo` lists them under `styles`.
                    let carry = this
                        .ivars()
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
                    let first = this
                        .ivars()
                        .cells
                        .borrow()
                        .iter()
                        .find(|c| changed.contains(&c.name))
                        .map(|c| c.name.clone());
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

    /// Build the menu bar in the current language and keep the items that
    /// the delegate updates.
    fn install_menus(&self) {
        let mtm = self.mtm();
        let app = NSApplication::sharedApplication(mtm);
        let menus = install_menu_bar(&app, self, mtm);
        *self.ivars().undo_item.borrow_mut() = Some(menus.undo);
        *self.ivars().redo_item.borrow_mut() = Some(menus.redo);
        *self.ivars().recent_menu.borrow_mut() = Some(menus.recent);
        *self.ivars().stop_kern_item.borrow_mut() = Some(menus.stop_kern);
        *self.ivars().join_item.borrow_mut() = Some(menus.join);
        *self.ivars().variation_item.borrow_mut() = Some(menus.variation);
        *self.ivars().vertical_text_item.borrow_mut() = Some(menus.vertical_text);
        *self.ivars().proportional_item.borrow_mut() = Some(menus.proportional);
        *self.ivars().one_pen_item.borrow_mut() = Some(menus.one_pen);
        *self.ivars().even_colour_item.borrow_mut() = Some(menus.even_colour);
        *self.ivars().auto_kern_vertical_item.borrow_mut() = Some(menus.auto_kern_vertical);
        // The window menu lists the app's windows only once it is the
        // application's windows menu. That is set after the main window
        // exists: set at launch, it kept the window out of the accessibility
        // tree (backlog item 250).
        if self.ivars().window.get().is_some() {
            app.setWindowsMenu(Some(&menus.window));
        }
        *self.ivars().window_menu.borrow_mut() = Some(menus.window);
        self.update_kerning_items();
    }

    /// Use the language that `settings.json` and the system ask for now.
    /// This runs on every tick, so `loveletter settings set language`
    /// reaches an open app within half a second. Long-lived windows get new
    /// captions in place, and the editor is reopened on the same glyph.
    /// Sheets take the new language the next time they open.
    fn follow_language(&self) {
        let wanted = language_in_effect();
        if wanted == loveletter_ui_text::language() {
            return;
        }
        loveletter_ui_text::set_language(wanted);
        self.install_menus();
        self.rebuild_recent_menu();
        self.update_history_items();
        self.recaption_main_window();
        self.refresh();
        if let Some(settings) = self.ivars().settings.borrow().as_ref() {
            settings.recaption(Settings::load().language);
        }
        self.recaption_compare_text();
        let editing = self
            .ivars()
            .editor
            .borrow()
            .as_ref()
            .filter(|e| e.window.isVisible())
            .and_then(|e| e.view.glyph_name());
        // An editor that was closed earlier is kept to be shown again: drop it
        // too, so that the next one opens in the new language.
        if let Some(editor) = self.ivars().editor.borrow_mut().take() {
            editor.window.orderOut(None);
        }
        if let Some(name) = editing {
            self.open_editor(&name);
        }
    }

    /// The main window's own captions, in the current language.
    fn recaption_main_window(&self) {
        let ivars = self.ivars();
        if let Some(score) = ivars.score_label.get() {
            score.setAccessibilityLabel(Some(&NSString::from_str(tr!("Score"))));
        }
        if let Some(field) = ivars.preview_text.get() {
            field.setPlaceholderString(Some(&NSString::from_str(tr!("Type to preview"))));
            field.setAccessibilityLabel(Some(&NSString::from_str(tr!("Preview text"))));
        }
        if let Some(master) = ivars.preview_master.get() {
            master.setAccessibilityLabel(Some(&NSString::from_str(tr!("Preview master"))));
        }
        if let Some(field) = ivars.editor_field.get() {
            field.setPlaceholderString(Some(&NSString::from_str(tr!("Glyph to edit"))));
            field.setAccessibilityLabel(Some(&NSString::from_str(tr!("Glyph to edit"))));
        }
        if let Some(button) = ivars.edit_button.get() {
            button.setTitle(&NSString::from_str(tr!("Edit")));
        }
        if let Some(popup) = ivars.style_popup.get() {
            popup.setAccessibilityLabel(Some(&NSString::from_str(tr!("Style"))));
        }
        if let Some(only) = ivars.style_only.get() {
            only.setTitle(&NSString::from_str(tr!("This style only")));
        }
        if let Some(place) = ivars.preview_place.get() {
            place.recaption();
        }
        if let Some(vertical) = ivars.preview_vertical.get() {
            vertical.setTitle(&NSString::from_str(tr!("Vertical")));
            vertical.setToolTip(Some(&NSString::from_str(tr!(
                "Set the preview as a column, top to bottom, in a pane at the right"
            ))));
        }
    }

    /// Undo and Redo name the change that they would undo or redo, and are
    /// enabled only when there is one.
    fn update_history_items(&self) {
        let ((undo, redo), style) = {
            let guard = self.ivars().session.borrow();
            let pair = guard
                .as_ref()
                .and_then(|s| s.next_undo_redo().ok())
                .unwrap_or((None, None));
            // In a family each style keeps its own history: name the style.
            let style = guard
                .as_ref()
                .filter(|s| s.styles().len() > 1)
                .map(|s| s.style());
            (pair, style)
        };
        let targets = (undo.as_ref().map(|e| e.id), redo.as_ref().map(|e| e.id));
        if targets
            != (
                self.ivars().undo_target.get(),
                self.ivars().redo_target.get(),
            )
        {
            self.forget_typing();
        }
        self.ivars().undo_target.set(targets.0);
        self.ivars().redo_target.set(targets.1);
        if let Some(item) = self.ivars().undo_item.borrow().as_ref() {
            let summary = undo.as_ref().map(|e| e.summary.as_str());
            let caption = match &style {
                Some(style) => ids::undo_caption_in(summary, style),
                None => ids::undo_caption(summary),
            };
            item.setTitle(&NSString::from_str(&caption));
            item.setEnabled(undo.is_some());
        }
        if let Some(item) = self.ivars().redo_item.borrow().as_ref() {
            let summary = redo.as_ref().map(|e| e.summary.as_str());
            let caption = match &style {
                Some(style) => ids::redo_caption_in(summary, style),
                None => ids::redo_caption(summary),
            };
            item.setTitle(&NSString::from_str(&caption));
            item.setEnabled(redo.is_some());
        }
    }

    /// Note the main window's frame, to be kept in `settings.json` where the
    /// next start finds it. A drag of the window or of its edge sends a
    /// frame for every step, so the frame is only noted here.
    /// [`Self::keep_noted_window_frame`] writes it once the frames stop
    /// coming. A window made transparent for a blackbox test keeps its frame
    /// too, and the test's own config folder holds it.
    fn note_window_frame(&self) {
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let frame = window.frame();
        // A miniaturised or hidden window has no frame worth keeping.
        if frame.size.width < 600.0 || frame.size.height < 320.0 {
            return;
        }
        let text = NSString::from_rect(frame).to_string();
        NOTED_FRAME.with(|noted| *noted.borrow_mut() = Some((text, false)));
    }

    /// Write the noted frame to `settings.json`, once. The tick calls this:
    /// a frame is written on the first tick that finds it unchanged since
    /// the tick before, so a drag writes one file when the person lets go.
    /// `now` writes it at once, for Quit.
    fn keep_noted_window_frame(&self, now: bool) {
        let settled = NOTED_FRAME.with(|noted| {
            let mut noted = noted.borrow_mut();
            match noted.as_mut() {
                Some((_, seen)) if !*seen && !now => {
                    *seen = true;
                    None
                }
                Some(_) => noted.take().map(|(text, _)| text),
                None => None,
            }
        });
        if let Some(text) = settled {
            let _ = Settings::update(|s| s.window_frame = Some(text));
        }
    }

    fn set_last_change(&self, text: &str) {
        if let Some(label) = self.ivars().last_change.get() {
            label.setStringValue(&NSString::from_str(text));
        }
    }

    /// Name a change of the font on the last-change line, in the words of
    /// the history: who made it and what it did. Every change goes through
    /// here, whether this window made it or another process did, so the line
    /// reads the same as `loveletter history` does for its newest change.
    fn show_change(&self, change: &loveletter_font::Change) {
        self.set_last_change(&ids::last_change_line(&change.actor, &change.summary));
    }

    /// [`Self::show_change`] for a change that took a change back and made
    /// another in its place, which leaves the history as long as it was:
    /// the newest change that the font has applied.
    fn show_newest_change(&self) {
        let newest = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .and_then(|session| session.next_undo_redo().ok()?.0);
        if let Some(entry) = newest {
            self.set_last_change(&ids::last_change_line(&entry.actor, &entry.summary));
        }
    }

    /// Add `line` to what the last-change line reads, after a semicolon.
    /// An empty `line` adds nothing.
    fn add_to_last_change(&self, line: &str) {
        if line.is_empty() {
            return;
        }
        let current = self
            .ivars()
            .last_change
            .get()
            .map(|l| l.stringValue().to_string())
            .unwrap_or_default();
        if current.is_empty() {
            self.set_last_change(line);
        } else {
            self.set_last_change(&format!("{current}; {line}"));
        }
    }

    /// Open the font named on the command line, if any, and show it.
    fn open_font_from_args(&self) {
        if let Some(path) = std::env::args_os().nth(1).map(PathBuf::from) {
            self.open_path(&path);
        }
    }

    /// A font handed over by Finder. AppKit also hands over a path that was
    /// given on the command line. That font is open already by then, so it
    /// is not opened twice.
    fn open_from_finder(&self, path: &std::path::Path) {
        let open_now = self.ivars().session.borrow().as_ref().map(|s| {
            let store = s.store();
            store
                .designspace_path()
                .unwrap_or_else(|| store.ufo_path())
                .to_path_buf()
        });
        let same = |a: &std::path::Path, b: &std::path::Path| {
            a.canonicalize()
                .ok()
                .is_some_and(|a| Some(a) == b.canonicalize().ok())
        };
        if open_now.is_some_and(|now| same(&now, path)) {
            return;
        }
        self.open_path(path);
    }

    /// Open the font at `path`, remember it, and show it. A refusal goes to
    /// the status line in plain words.
    fn open_path(&self, path: &std::path::Path) {
        match loveletter_font::timing::timed("open the font", || {
            FamilySession::open(path, None, ACTOR)
        }) {
            Ok(session) => {
                self.install_session(session);
                self.set_last_change("");
                self.remember(path);
                self.refresh();
            }
            Err(e) => {
                self.set_status(&plain_error(tr!("Could not open the font"), &e));
                // A status line is easy to miss in a window that looks empty,
                // so the reason and the next step go in an alert. The app
                // stays open for Open Recent or another font.
                if let Some(window) = self.ivars().window.get() {
                    let mut detail = loveletter_ui_text::message(&e.message);
                    if let Some(hint) = &e.hint {
                        detail = format!("{detail}\n\n{}", loveletter_ui_text::message(hint));
                    }
                    crate::alert::show(
                        self.mtm(),
                        window,
                        &crate::alert::Alert {
                            id: ids::OPEN_FAILED_ALERT,
                            title: tr!("Could not open the font"),
                            detail: &detail,
                            buttons: &[crate::alert::Button {
                                caption: tr!("OK"),
                                id: ids::OPEN_FAILED_OK,
                            }],
                            critical: false,
                        },
                        |_| {},
                    );
                }
            }
        }
    }

    /// File > Open…: the platform's file panel, for a designspace, a UFO
    /// package or a folder that holds one.
    fn choose_font_to_open(&self) {
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(true);
        panel.setTreatsFilePackagesAsDirectories(false);
        panel.setPrompt(Some(&NSString::from_str(tr!("Open"))));
        panel.setMessage(Some(&NSString::from_str(tr!(
            "Choose a .designspace, a .ufo, or a folder holding one"
        ))));
        // The panel starts in the folder that holds the open font, as the
        // Open panel of a document app starts beside the front document.
        // With no font open, the panel starts where macOS puts it: in the
        // folder that the person used last.
        let beside = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .and_then(|session| session.folder());
        if let Some(folder) = beside {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&folder.display().to_string()));
            panel.setDirectoryURL(Some(&url));
        }
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            self.open_path(&PathBuf::from(path.to_string()));
        }
    }

    /// Put `path` at the top of the recent list and redraw the menu.
    fn remember(&self, path: &std::path::Path) {
        if let Err(e) = RecentFonts::update(|r| r.add(path)) {
            self.set_status(&plain_error(tr!("Could not update the recent list"), &e));
        }
        self.rebuild_recent_menu();
    }

    /// File > Open Recent: one item per remembered font, then Clear Menu.
    fn rebuild_recent_menu(&self) {
        let Some(menu) = self.ivars().recent_menu.borrow().clone() else {
            return;
        };
        let mtm = self.mtm();
        menu.removeAllItems();
        let recent = RecentFonts::load();
        for (i, path) in recent.fonts.iter().enumerate() {
            let title = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            // SAFETY: `openRecent:` is implemented by the delegate, which outlives the menu.
            let item = unsafe {
                let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(&title),
                    Some(sel!(openRecent:)),
                    ns_string!(""),
                );
                item.setTarget(Some(self));
                item
            };
            item.setTag(i as isize);
            item.setToolTip(Some(&NSString::from_str(&path.display().to_string())));
            item.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::recent_item(i))));
            menu.addItem(&item);
        }
        if !recent.fonts.is_empty() {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        // SAFETY: as above.
        let clear = unsafe {
            let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(tr!("Clear Menu")),
                Some(sel!(clearRecent:)),
                ns_string!(""),
            );
            item.setTarget(Some(self));
            item
        };
        clear.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_CLEAR_RECENT)));
        clear.setEnabled(!recent.fonts.is_empty());
        menu.addItem(&clear);
    }

    /// File > New Font…: ask for family, style and folder in a sheet.
    fn show_new_font_sheet(&self) {
        if self.ivars().new_font.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let folder = self
            .ivars()
            .last_folder
            .borrow()
            .clone()
            .unwrap_or_else(default_folder);
        let sheet = NewFontSheet::new(self.mtm(), self, &folder);
        begin_sheet(window, &sheet.window);
        *self.ivars().new_font.borrow_mut() = Some(sheet);
    }

    fn close_new_font_sheet(&self) {
        let Some(sheet) = self.ivars().new_font.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Glyph > New Glyph…: a sheet for the glyph's name, code point and advance.
    fn show_new_glyph_sheet(&self) {
        if self.ivars().new_glyph.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = NewGlyphSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().new_glyph.borrow_mut() = Some(sheet);
    }

    fn close_new_glyph_sheet(&self) {
        let Some(sheet) = self.ivars().new_glyph.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Create: add the glyph exactly as `loveletter glyph new` would, then
    /// dismiss the sheet. A refusal stays in the sheet with its reason.
    fn create_new_glyph(&self) {
        let Some(sheet) = self.ivars().new_glyph.borrow().clone() else {
            return;
        };
        let name = sheet.name.stringValue().to_string();
        let name = name.trim();
        if name.is_empty() {
            sheet.show_error(tr!("A glyph needs a name."));
            return;
        }
        let advance_text = sheet.advance.stringValue().to_string().trim().to_owned();
        let advance = advance_text.parse::<f64>().unwrap_or(500.0);
        let unicode = parse_code_point(&sheet.unicode.stringValue().to_string());
        let mut unicodes = Vec::new();
        if let Some(ch) = unicode {
            unicodes.push(ch);
        }
        let parts: Vec<String> = sheet
            .ligature_of
            .stringValue()
            .to_string()
            .split(',')
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect();
        let op = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            if parts.is_empty() {
                Ok(Op::AddGlyph {
                    name: name.to_owned(),
                    unicodes,
                    advance,
                })
            } else {
                // As with `glyph new --ligature-of`: as wide as its parts,
                // unless the advance was changed.
                let width = (advance_text != "500").then_some(advance);
                loveletter_font::ops::new_ligature_op(
                    session.font(),
                    name,
                    &parts,
                    loveletter_font::model::LigatureKind::Liga,
                    unicodes,
                    width,
                )
            }
        };
        let op = match op {
            Ok(op) => op,
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not add the glyph"), &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_new_glyph_sheet();
                    this.refresh();
                }
                Err(e) => {
                    sheet.show_error(&plain_error(tr!("Could not add the glyph"), &e));
                }
            },
        );
    }

    /// Glyph > Delete Glyph: remove the field's glyph; undo restores it
    /// whole. When other glyphs are built on it, ask first, because `glyph
    /// delete` refuses in that case. The choices are: keep them drawn as they
    /// stand, delete them too, or cancel.
    fn delete_field_glyph(&self) {
        use loveletter_font::dependents::{OnDependents, built_on};
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let dependents = match self.ivars().session.borrow().as_ref() {
            Some(session) => built_on(session.font(), &name),
            None => return,
        };
        if dependents.is_empty() {
            self.delete_glyph(&name, OnDependents::Refuse);
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let this = self.retain();
        crate::alert::show(
            self.mtm(),
            window,
            &crate::alert::Alert {
                id: ids::DELETE_GLYPH_ALERT,
                title: &trf!("Other glyphs are built on {}", name),
                detail: &trf!(
                    "{}. Keep them, each drawn as it stands, or delete them too? Either way {} goes, in one change that Undo takes back.",
                    loveletter_ui_text::built_on(&dependents),
                    name
                ),
                buttons: &[
                    crate::alert::Button {
                        caption: tr!("Keep Them as Drawn"),
                        id: ids::DELETE_GLYPH_DETACH,
                    },
                    crate::alert::Button {
                        caption: tr!("Delete Them Too"),
                        id: ids::DELETE_GLYPH_WITH_DEPENDENTS,
                    },
                    crate::alert::Button {
                        caption: tr!("Cancel"),
                        id: ids::DELETE_GLYPH_CANCEL,
                    },
                ],
                critical: false,
            },
            move |answer| match answer {
                0 => this.delete_glyph(&name, OnDependents::Detach),
                1 => this.delete_glyph(&name, OnDependents::Delete),
                _ => {}
            },
        );
    }

    /// Delete `name` as `glyph delete` does with `on_dependents`.
    fn delete_glyph(&self, name: &str, on_dependents: loveletter_font::dependents::OnDependents) {
        let op = match self.ivars().session.borrow().as_ref() {
            Some(session) => {
                loveletter_font::dependents::delete_op(session.font(), name, on_dependents)
            }
            None => return,
        };
        match op {
            Ok(deletion) => self.glyph_execute(deletion.op),
            Err(e) => self.set_status(&plain_error(tr!("Could not delete the glyph"), &e)),
        }
    }

    /// Glyph > Derive Glyph: accept the field's placeholder into the font.
    fn derive_field_glyph(&self) {
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        self.glyph_execute(Op::DeriveGlyph { glyph: name });
    }

    /// Glyph > Derive All Glyphs: accept every placeholder that has strokes,
    /// as one change: what `glyph derive --all` does.
    fn derive_all_glyphs(&self) {
        let op = match self.ivars().session.borrow().as_ref() {
            Some(session) => loveletter_font::derive_all_op(session.font()),
            None => return,
        };
        match op {
            Ok(op) => self.glyph_execute(op),
            Err(e) => self.set_status(&plain_error(tr!("Could not derive the glyphs"), &e)),
        }
    }

    /// Glyph > Redraw Ligature: draw the field's ligature again from its
    /// letters as they are now, the way it was drawn, as `glyph
    /// redraw-ligature` does. This is one undo step, after which the ligature
    /// follows its letters. A ligature that is already drawn this way does
    /// not change, and the status reports this.
    fn redraw_field_ligature(&self) {
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let redraw = match self.ivars().session.borrow().as_ref() {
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

    /// Glyph > Draw Left Form: draw a left form for the field's Han part from
    /// its strokes, and compose again the characters that have it on their
    /// left, as `glyph draw-left-form` does. This is one undo step.
    fn draw_field_left_form(&self) {
        self.draw_field_form(
            loveletter_font::reduced_forms::draw_left_forms,
            ids::left_form_line,
            tr!("Could not draw the left form"),
        );
    }

    /// Glyph > Draw Wide Form: draw a wide form for the field's Han part from
    /// its strokes, and compose again the characters that have it in a stack,
    /// as `glyph draw-wide-form` does. This is one undo step.
    fn draw_field_wide_form(&self) {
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
        let drawn = match self.ivars().session.borrow().as_ref() {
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
                    this.set_status(&line(&drawn));
                }
                Err(e) => this.set_status(&plain_error(failed, &e)),
            },
        );
    }

    /// Glyph > Add Flourish and Remove Flourish: give the field's glyph the
    /// flourish that fits it, or take its flourish off, as `glyph flourish`
    /// does. This is one undo step.
    fn flourish_field_glyph(&self, remove: bool) {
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
        let done = match self.ivars().session.borrow().as_ref() {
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
                    this.set_status(&ids::flourish_line(&done));
                }
                Err(e) => this.set_status(&plain_error(failed, &e)),
            },
        );
    }

    /// Whether the main window's field names a Han part that Draw Left Form
    /// can act on.
    fn field_offers_left_form(&self) -> bool {
        self.field_offers(loveletter_font::reduced_forms::offers_left_form)
    }

    /// Whether the main window's field names a Han part that Draw Wide Form
    /// can act on.
    fn field_offers_wide_form(&self) -> bool {
        self.field_offers(loveletter_font::reduced_forms::offers_wide_form)
    }

    /// Whether `offers` holds for the glyph that the main window's field names.
    fn field_offers(&self, offers: fn(&loveletter_font::Font, &str) -> bool) -> bool {
        let name = self
            .ivars()
            .editor_field
            .get()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        self.ivars()
            .session
            .try_borrow()
            .ok()
            .and_then(|guard| guard.as_ref().map(|s| offers(s.font(), name.trim())))
            .unwrap_or(false)
    }

    /// Whether the main window's field names a ligature of letters (not a
    /// coding ligature): the glyphs that Redraw Ligature is offered for.
    fn field_names_ligature_of_letters(&self) -> bool {
        let name = self
            .ivars()
            .editor_field
            .get()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        let name = name.trim();
        self.ivars()
            .session
            .try_borrow()
            .ok()
            .and_then(|guard| {
                guard.as_ref().and_then(|s| {
                    s.font().glyphs.get(name).map(|g| {
                        g.ligature_of.len() >= 2
                            && !loveletter_font::code_ligatures::is_code_glyph(g)
                    })
                })
            })
            .unwrap_or(false)
    }

    /// Whether the glyph named in the main window's field has outline
    /// corrections, so that Clear Outline Corrections has something to clear.
    fn field_has_corrections(&self) -> bool {
        let name = self
            .ivars()
            .editor_field
            .get()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        let name = name.trim();
        self.ivars()
            .session
            .try_borrow()
            .ok()
            .and_then(|guard| {
                guard
                    .as_ref()
                    .and_then(|s| s.font().glyphs.get(name).map(|g| !g.overrides.is_empty()))
            })
            .unwrap_or(false)
    }

    /// Whether the glyph named in the main window's field is baked, so that
    /// Fit Skeleton to Outline has an outline to fit.
    fn field_is_baked(&self) -> bool {
        let name = self
            .ivars()
            .editor_field
            .get()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        let name = name.trim();
        self.ivars()
            .session
            .try_borrow()
            .ok()
            .and_then(|guard| {
                guard
                    .as_ref()
                    .and_then(|s| s.font().glyphs.get(name).map(|g| g.baked))
            })
            .unwrap_or(false)
    }

    /// Glyph > Absorb Outline Overrides: take the corrections that the pen
    /// can draw into the field's glyph, as `glyph override absorb` does, in
    /// one undo step.
    fn absorb_field_corrections(&self) {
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
                    this.show_carry();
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
    fn fit_field_skeleton(&self) {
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
                    this.show_carry();
                    this.set_status(&line);
                }
                Err(e) => this.set_status(&plain_error(
                    tr!("Could not fit a skeleton to the outline"),
                    &e,
                )),
            },
        );
    }

    /// Glyph > Clear Outline Corrections: take away every correction of the
    /// field's glyph, as `glyph override clear` does, in one undo step.
    fn clear_field_corrections(&self) {
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let line = trf!("Cleared the outline corrections of {}.", name);
        self.edit(
            {
                let name = name.clone();
                move |session| {
                    session.execute_built(|font| {
                        loveletter_font::outline_overrides::clear_op(font, &name, None)
                    })
                }
            },
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_carry();
                    this.set_status(&line);
                    if let Some(editor) = this.ivars().editor.borrow().as_ref()
                        && editor.view.glyph_name().as_deref() == Some(name.as_str())
                    {
                        editor.set_status(&line);
                    }
                }
                Err(e) => this.set_status(&plain_error(tr!("Could not clear the corrections"), &e)),
            },
        );
    }

    /// The glyph named in the main window's field, or nothing (with a hint).
    fn field_glyph_name(&self) -> Option<String> {
        let name = self
            .ivars()
            .editor_field
            .get()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        let name = name.trim().to_owned();
        if name.is_empty() {
            self.set_status(tr!(
                "Type a glyph name first, or click a glyph in the grid."
            ));
            return None;
        }
        Some(name)
    }

    /// Click a grid cell: it becomes the current glyph, named in the field.
    fn select_glyph(&self, name: &str) {
        if let Some(field) = self.ivars().editor_field.get() {
            field.setStringValue(&NSString::from_str(name));
        }
        self.set_status(&trf!("Selected {}", name));
    }

    /// Run a glyph-level op on the field's glyph and refresh, like the editor does.
    fn glyph_execute(&self, op: Op) {
        self.edit(
            move |session| session.execute(op),
            |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_rekern();
                }
                Err(e) => this.set_status(&plain_error(tr!("Could not change the glyph"), &e)),
            },
        );
    }

    /// Choose…: the platform's folder picker fills the Folder field.
    fn choose_new_font_folder(&self) {
        let Some(sheet) = self.ivars().new_font.borrow().clone() else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseDirectories(true);
        panel.setCanChooseFiles(false);
        panel.setCanCreateDirectories(true);
        panel.setPrompt(Some(&NSString::from_str(tr!("Choose"))));
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            sheet.set_folder(&PathBuf::from(path.to_string()));
        }
    }

    /// Create: write the font exactly as `loveletter font new` would, open
    /// it, and dismiss the sheet. A refusal stays in the sheet with its reason.
    fn create_new_font(&self) {
        let Some(sheet) = self.ivars().new_font.borrow().clone() else {
            return;
        };
        let folder = sheet.folder_path();
        let created =
            new_font_store(&folder, &sheet.family_name(), &sheet.style_name()).and_then(|store| {
                let path = store
                    .designspace_path()
                    .unwrap_or_else(|| store.ufo_path())
                    .to_path_buf();
                FamilySession::open(&path, None, ACTOR)
            });
        match created {
            Ok(session) => {
                let created = session.store().designspace_path().map(PathBuf::from);
                self.install_session(session);
                *self.ivars().last_folder.borrow_mut() = Some(folder);
                self.set_last_change("");
                self.close_new_font_sheet();
                if let Some(path) = created {
                    self.remember(&path);
                }
                self.refresh();
            }
            Err(e) => sheet.show_error(&plain_error(tr!("Could not create the font"), &e)),
        }
    }

    /// Read the session again and redraw the title, list and status line.
    /// Every change ends in this block, and `LOVELETTER_TIMING` times it as a whole.
    fn refresh(&self) {
        loveletter_font::timing::timed("app: refresh (grid, status, sheets)", || {
            self.refresh_now()
        });
    }

    fn refresh_now(&self) {
        let guard = self.ivars().session.borrow();
        let Some(session) = guard.as_ref() else {
            drop(guard);
            self.set_status(ids::status_no_font());
            self.set_score("");
            *self.ivars().last_score.borrow_mut() = None;
            self.update_preview();
            self.update_history_items();
            self.update_kerning_items();
            self.refresh_kerning_check();
            return;
        };
        let font = session.font();
        // In a family, the glyphs that this style draws its own way.
        let own = session.overridden();
        // An alternate sits beside the glyph that it stands in for; a base
        // with regional forms gets a badge with their locales.
        let forms = loveletter_font::locale_forms::bases_with_forms(font);
        let cells: Vec<CellContent> = loveletter_font::timing::timed_sized(
            "app: grid cells (order, sha)",
            || {
                ids::grid_glyphs(font)
                    .into_iter()
                    .map(|g| CellContent {
                        name: g.name.clone(),
                        character: g
                            .unicodes
                            .first()
                            .map(|c| c.to_string())
                            .unwrap_or_default(),
                        identifier: ids::glyph_cell(&g.name),
                        text: ids::glyph_cell_text(
                            &g.name,
                            status_word(g.status),
                            own.contains(&g.name),
                        ),
                        placeholder: g.status == loveletter_font::GlyphStatus::Placeholder,
                        outline_sha: outline_sha(g),
                        badge: ids::glyph_cell_badge(g, &forms),
                    })
                    .collect()
            },
            |cells: &Vec<CellContent>| format!("{} cells", cells.len()),
        );
        // A cell is drawn only when the grid asks for it. So the overview
        // keeps the font beside the cells and builds the scene at that point,
        // and a font of thousands of glyphs does not build a scene for each.
        let grid_font = loveletter_font::timing::timed("app: grid font clone", || {
            std::rc::Rc::new(font.clone())
        });
        let (mut placeholder, mut derived, mut designed) = (0, 0, 0);
        for g in font.glyphs.values() {
            match g.status {
                loveletter_font::GlyphStatus::Placeholder => placeholder += 1,
                loveletter_font::GlyphStatus::Derived => derived += 1,
                loveletter_font::GlyphStatus::Designed => designed += 1,
            }
        }
        let mut status = ids::status_line(font.glyphs.len(), placeholder, derived, designed);
        // Joined forms that an older Loveletter drew are reported where the
        // counts are, so that a font opened after an update shows this
        // before anything is built.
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
        drop(guard);

        loveletter_font::timing::timed("app: grid reload (cells clone, collection view)", || {
            if let Some(overview) = self.ivars().overview.get() {
                overview.set_cells(cells.clone(), grid_font);
            }
            *self.ivars().cells.borrow_mut() = cells;
            if let Some(grid) = self.ivars().grid.get() {
                grid.reloadData();
            }
        });
        if let Some(window) = self.ivars().window.get() {
            window.setTitle(&NSString::from_str(&title));
        }
        self.set_status(&status);
        self.queue_score();
        self.rebuild_style_popup();
        self.rebuild_master_popup();
        if let Some(sliders) = self.ivars().axis_sliders.get() {
            sliders.rebuild(&axes);
        }
        if let Some(place) = self.ivars().preview_place.get() {
            place.fit_sliders();
        }
        self.update_preview();
        self.update_history_items();
        self.update_kerning_items();
        self.refresh_editor();
        self.refresh_masters_sheet();
        self.refresh_check_sheet();
        self.refresh_proof_sheet();
        self.refresh_compare_text();
        self.refresh_join_check_sheet();
        self.refresh_notes_sheet();
        self.refresh_history_sheet();
        self.refresh_pairs_sheet();
        self.refresh_kerning_check();
        // The sheets that read the font: an agent's `font coverage
        // --save-frequency` or `kern set` while they are up appears in them.
        self.follow_compose_han_frequency();
        self.refresh_voice_marks();
    }

    /// The Kerning Voice sheet's marks line and Teach the Voice follow the
    /// font, so that pairs that an agent kerned meanwhile are there to teach.
    fn refresh_voice_marks(&self) {
        let Some(sheet) = self.ivars().voice_sheet.borrow().clone() else {
            return;
        };
        let (marks, can_teach) = self.voice_marks_now();
        sheet.show_marks(&marks, can_teach);
    }

    /// The style switcher lists the family's styles, with the open one
    /// chosen; it is off in a family of one.
    fn rebuild_style_popup(&self) {
        let Some(popup) = self.ivars().style_popup.get() else {
            return;
        };
        let (names, current): (Vec<String>, String) = {
            let guard = self.ivars().session.borrow();
            match guard.as_ref() {
                Some(session) => (
                    session.styles().into_iter().map(|s| s.name).collect(),
                    session.style(),
                ),
                None => (Vec::new(), String::new()),
            }
        };
        let listed: Vec<String> = (0..popup.numberOfItems())
            .map(|i| popup.itemTitleAtIndex(i).to_string())
            .collect();
        if listed != names {
            popup.removeAllItems();
            for name in &names {
                popup.addItemWithTitle(&NSString::from_str(name));
            }
        }
        popup.selectItemWithTitle(&NSString::from_str(&current));
        popup.setEnabled(names.len() > 1);
        // The scope controls follow the session: off in a family of one, and
        // the caption only while edits stay in the open style.
        let in_family = names.len() > 1;
        let only = in_family
            && self
                .ivars()
                .session
                .borrow()
                .as_ref()
                .is_some_and(|s| s.only());
        if let Some(only_box) = self.ivars().style_only.get() {
            only_box.setEnabled(in_family);
            only_box.setState(if only {
                objc2_app_kit::NSControlStateValueOn
            } else {
                objc2_app_kit::NSControlStateValueOff
            });
        }
        if let Some(caption) = self.ivars().edit_scope.get() {
            caption.setStringValue(&NSString::from_str(&if only {
                ids::edit_scope_line(&current)
            } else {
                String::new()
            }));
        }
        // A family of one has no style to switch to and no scope to choose.
        // The three controls are hidden, and their row closes up around the
        // glyph to edit. A second style brings them back.
        if let (Some(only_box), Some(caption)) =
            (self.ivars().style_only.get(), self.ivars().edit_scope.get())
        {
            popup.setHidden(!in_family);
            only_box.setHidden(!in_family);
            caption.setHidden(!in_family);
        }
    }

    /// The style switcher: open the chosen style of the family in place of
    /// the open one. The editor stays on its glyph and follows the switch;
    /// the scope (this style only) carries over.
    fn switch_style(&self) {
        let Some(name) = self
            .ivars()
            .style_popup
            .get()
            .and_then(|p| p.titleOfSelectedItem())
            .map(|t| t.to_string())
        else {
            return;
        };
        let (path, only) = {
            let guard = self.ivars().session.borrow();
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
                self.install_session(session);
                self.set_last_change("");
                self.refresh();
            }
            Err(e) => {
                self.set_status(&plain_error(tr!("Could not open the style"), &e));
                self.rebuild_style_popup();
            }
        }
    }

    /// After an edit that reached other styles: which styles took it and
    /// which kept their own drawing, on the last-change line.
    fn show_carry(&self) {
        if let Some(line) = self.take_carry_line() {
            self.add_to_last_change(&line);
        }
    }

    /// The last edit's carry, taken once. `None` when the edit reached no
    /// other style and no style kept its own drawing.
    fn take_carry_line(&self) -> Option<String> {
        let (carry, kept_here) = {
            let mut guard = self.ivars().session.borrow_mut();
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

    /// An edit made from a menu or sheet reaches other styles too. After
    /// whatever the action wrote on the last-change line, the tick adds
    /// where the edit went.
    fn show_pending_carry(&self) {
        let Some(line) = self.take_carry_line() else {
            return;
        };
        let current = self
            .ivars()
            .last_change
            .get()
            .map(|l| l.stringValue().to_string())
            .unwrap_or_default();
        if current.is_empty() {
            self.set_last_change(&line);
        } else {
            self.set_last_change(&format!("{current}; {line}"));
        }
    }

    /// The master that the preview popup names; `Default` without a font.
    fn selected_master(&self) -> String {
        self.ivars()
            .preview_master
            .get()
            .and_then(|p| p.titleOfSelectedItem())
            .map(|t| t.to_string())
            .unwrap_or_else(|| ids::PREVIEW_DEFAULT_MASTER.to_owned())
    }

    /// The popup lists the font's own style and every master; the chosen
    /// one stays chosen while it exists.
    fn rebuild_master_popup(&self) {
        let Some(popup) = self.ivars().preview_master.get() else {
            return;
        };
        let wanted: Vec<String> = {
            let guard = self.ivars().session.borrow();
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
        let current: Vec<String> = popup.itemTitles().iter().map(|t| t.to_string()).collect();
        if current == wanted {
            return;
        }
        let selected = self.selected_master();
        popup.removeAllItems();
        for title in &wanted {
            popup.addItemWithTitle(&NSString::from_str(title));
        }
        let keep = if wanted.contains(&selected) {
            selected
        } else {
            ids::PREVIEW_DEFAULT_MASTER.to_owned()
        };
        popup.selectItemWithTitle(&NSString::from_str(&keep));
    }

    /// The axes lines and the masters list, written as the sheet and the CLI write them.
    fn masters_lines(&self) -> (String, String) {
        let guard = self.ivars().session.borrow();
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

    /// Font > Masters…: the sheet, filled from the font.
    fn show_masters_sheet(&self) {
        if self.ivars().masters.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to give it masters."));
            return;
        }
        let (axes, list) = self.masters_lines();
        let sheet = MastersSheet::new(self.mtm(), self, &axes, &list);
        begin_sheet(window, &sheet.window);
        *self.ivars().masters.borrow_mut() = Some(sheet);
    }

    /// Ask for what `check` and `font review` report about the font as it
    /// is now, off the main thread, because a review of the whole font takes
    /// seconds. Returns `false` when no font is open.
    fn request_check(&self) -> bool {
        let (font, family, reviews) = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return false;
            };
            // The findings beside the family's other styles are worked out
            // on the job's thread, because they may read those styles.
            let family = loveletter_compile::family_findings::for_check(
                session.store().designspace_path(),
                session.store().ufo_path(),
            );
            let reviews = loveletter_compile::score_cache::reviews_for_check(
                session.store().build_path().to_path_buf(),
            );
            (session.font().clone(), family, reviews)
        };
        self.ivars()
            .check_job
            .borrow_mut()
            .request(font, family, Some(reviews));
        if let Some(sheet) = self.ivars().check.borrow().as_ref() {
            sheet.set_checking(true);
        }
        true
    }

    /// On the tick: show the rows once they match the font as it is now.
    fn poll_check(&self) {
        let rows = self.ivars().check_job.borrow_mut().poll();
        let Some(rows) = rows else {
            return;
        };
        *self.ivars().check_rows.borrow_mut() = rows;
        if let Some(sheet) = self.ivars().check.borrow().clone() {
            sheet.set_rows(self.mtm(), self, &self.check_rows_with_release());
            sheet.set_checking(false);
        }
    }

    /// Glyph > Notes…: write a note about the open glyph, its selected point
    /// or a marked region, or the preview's text; see every note.
    fn show_notes_sheet(&self) {
        if self.ivars().notes.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to write notes on it."));
            return;
        }
        // What is selected in the preview now, before the sheet takes the
        // keyboard and the field forgets its selection.
        *self.ivars().preview_selection.borrow_mut() = self.preview_selected_text();
        let sheet = NotesSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        if let Some(r) = self
            .ivars()
            .editor
            .borrow()
            .as_ref()
            .filter(|e| e.window.isVisible())
            .and_then(|e| e.view.marked_region())
        {
            sheet.show_region(r.x0, r.y0, r.width(), r.height());
        }
        *self.ivars().notes.borrow_mut() = Some(sheet);
        self.refresh_notes_sheet();
        // What the person marked is most likely what they mean: the text that
        // they selected, or else a point or region on the canvas.
        let targets = self.note_targets();
        let chosen = self
            .ivars()
            .preview_selection
            .borrow()
            .as_ref()
            .and_then(|s| {
                targets
                    .iter()
                    .find(|(_, t)| matches!(t, NoteTarget::TextRun { text, .. } if text == s))
            })
            .or_else(|| {
                targets.iter().rfind(|(_, t)| {
                    matches!(t, NoteTarget::Region { .. } | NoteTarget::Handle { .. })
                })
            })
            .map(|(_, t)| t.clone());
        if let (Some(sheet), Some(target)) = (self.ivars().notes.borrow().as_ref(), chosen) {
            sheet.select_target(&target);
        }
    }

    /// The preview's selected text, while the field is being edited and
    /// something is selected in it.
    fn preview_selected_text(&self) -> Option<String> {
        let field = self.ivars().preview_text.get()?;
        let editor = field.currentEditor()?;
        let range = editor.selectedRange();
        if range.length == 0 {
            return None;
        }
        let whole = field.stringValue().to_string();
        let text: Vec<u16> = whole.encode_utf16().collect();
        let end = (range.location + range.length).min(text.len());
        let start = range.location.min(end);
        let selected = String::from_utf16_lossy(&text[start..end]);
        let selected = selected.trim();
        // Select All does not mean that the person chose part of the text,
        // and the whole text is offered on its own.
        if selected.is_empty() || selected == whole.trim() {
            return None;
        }
        Some(selected.to_owned())
    }

    fn close_notes_sheet(&self) {
        let Some(sheet) = self.ivars().notes.borrow_mut().take() else {
            return;
        };
        *self.ivars().preview_selection.borrow_mut() = None;
        sheet.stop();
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// The choices a new note may be about: the glyph in the editor (or
    /// named in the main window), its selected point and marked region, and
    /// the preview's text.
    fn note_targets(&self) -> Vec<(String, NoteTarget)> {
        let mut out = Vec::new();
        let guard = self.ivars().session.borrow();
        let Some(session) = guard.as_ref() else {
            return out;
        };
        let font = session.font();
        let editor = self
            .ivars()
            .editor
            .borrow()
            .clone()
            .filter(|e| e.window.isVisible());
        let glyph = editor
            .as_ref()
            .and_then(|e| e.view.glyph_name())
            .or_else(|| {
                self.ivars()
                    .editor_field
                    .get()
                    .map(|f| f.stringValue().to_string())
            })
            .filter(|g| font.glyph(g).is_ok());
        if let Some(glyph) = glyph {
            out.push((
                ids::note_target_glyph(&glyph),
                NoteTarget::Glyph {
                    glyph: glyph.clone(),
                },
            ));
            if let Some(view) = editor.as_ref().map(|e| &e.view) {
                if let Some(handle) = view.selected_handle() {
                    out.push((
                        ids::note_target_handle(&handle, &glyph),
                        NoteTarget::Handle {
                            glyph: glyph.clone(),
                            handle,
                        },
                    ));
                }
                if let Some(r) = view.marked_region() {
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
        let text = self
            .ivars()
            .preview_text
            .get()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        if !text.trim().is_empty() {
            out.push((
                ids::note_target_text(&text),
                loveletter_font::notes::text_run(font, &text),
            ));
            // Text selected when Notes opened, then each word on its own, so
            // that a note can be about part of the preview without a pointer.
            let selection = self.ivars().preview_selection.borrow().clone();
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

    /// Every note as the sheet lists it, oldest first. A resolved note names
    /// the change that answered it, once the sheet has read that change's
    /// name from the history (off the main thread: see
    /// [`NotesSheet::read_summaries`]).
    fn note_rows(&self, sheet: &NotesSheet) -> Vec<NoteRow> {
        let guard = self.ivars().session.borrow();
        let Some(session) = guard.as_ref() else {
            return Vec::new();
        };
        let open_only = sheet.open_only();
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
                        match &sheet.summary(by) {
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
                NoteRow {
                    id: n.id,
                    line,
                    glyph,
                    resolved_by,
                }
            })
            .collect()
    }

    /// The font changed, or a control moved: the sheet follows, and reads
    /// the names of changes that a resolved note newly refers to.
    fn refresh_notes_sheet(&self) {
        let Some(sheet) = self.ivars().notes.borrow().clone() else {
            return;
        };
        let wanted = self.ivars().session.borrow().as_ref().map(|session| {
            (
                session.store().root().to_owned(),
                loveletter_font::notes::resolving_changes(session.font()),
            )
        });
        if let Some((root, wanted)) = wanted {
            sheet.read_summaries(root, wanted);
        }
        sheet.set_targets(&self.note_targets());
        sheet.set_rows(self.mtm(), self, self.note_rows(&sheet));
    }

    /// The tick: collect the names of the changes that resolved notes, and
    /// show them in the list.
    fn poll_notes_sheet(&self) {
        let Some(sheet) = self.ivars().notes.borrow().clone() else {
            return;
        };
        let Some(read) = sheet.poll_summaries() else {
            return;
        };
        if let Err(e) = read {
            sheet.show_error(&plain_error(tr!("Could not read the history"), &e));
        }
        self.refresh_notes_sheet();
    }

    /// A pin on the canvas was pressed, or reached with N and opened with
    /// Return: Notes opens with that note chosen.
    pub fn editor_open_note(&self, id: u64) {
        self.show_notes_sheet();
        let Some(sheet) = self.ivars().notes.borrow().clone() else {
            return;
        };
        sheet.choose_id(id);
        self.refresh_notes_sheet();
    }

    /// Move placed mark `index` of `glyph` by `delta` font units: a drag or
    /// an arrow key on the canvas, one recorded op.
    pub fn editor_nudge_mark(&self, glyph: &str, index: usize, delta: (f64, f64)) {
        // The op states where the mark ends up, so it is worked out from the
        // font as it is on disk, under the lock. Otherwise the op would write
        // over an agent's change since the last tick (an undo).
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

    /// Move a point of the drawn outline of `glyph`, or one of its handles,
    /// by `by` font units: a drag or an arrow key on the canvas. It is one
    /// change, the one that `glyph override add` makes, worked out from the
    /// font as it is on disk.
    pub fn editor_move_outline_point(
        &self,
        glyph: &str,
        at: loveletter_font::outline_overrides::At,
        handle: Option<loveletter_font::OverrideHandle>,
        by: [f64; 2],
    ) {
        let glyph = glyph.to_owned();
        self.editor_execute_built(tr!("Could not move the point"), move |font| {
            loveletter_font::outline_overrides::add_op(
                font,
                &glyph,
                Some(&at),
                Some(by),
                handle,
                None,
            )
            .map(|(op, _)| op)
        });
    }

    /// Clear outline corrections `ids` of `glyph` (all of them without
    /// ids): Delete on the canvas, one change that `glyph override clear`
    /// makes.
    pub fn editor_clear_corrections(&self, glyph: &str, ids: Option<Vec<u32>>) {
        let glyph = glyph.to_owned();
        self.editor_execute_built(tr!("Could not clear the corrections"), move |font| {
            loveletter_font::outline_overrides::clear_op(font, &glyph, ids.as_deref())
        });
    }

    /// Run, through [`Self::editor_execute`], an op worked out from the font
    /// as it is on disk (see `Session::execute_built`). A refusal stays in
    /// the editor's status line after the selection that the edit reports.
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
                Err(e) => {
                    let line = plain_error(&failed, &e);
                    match this.ivars().editor.borrow().clone() {
                        Some(editor) => editor.view.set_notice(&line),
                        None => this.editor_status(&line),
                    }
                }
            },
        );
    }

    /// Say that a change dropped outline corrections, because it reshaped
    /// or deleted the strokes that they were anchored to: in the main
    /// window's status line, and in the editor's after its selection.
    fn say_dropped(&self, dropped: &[loveletter_font::outline_overrides::DroppedOverride]) {
        if dropped.is_empty() {
            return;
        }
        let line = ids::corrections_dropped_line(dropped.len());
        self.set_status(&line);
        if let Some(editor) = self.ivars().editor.borrow().clone()
            && editor.window.isVisible()
        {
            editor.view.set_notice(&line);
        }
    }

    /// Mark Region in Notes: the typed region becomes the canvas's marked
    /// region for the glyph in the editor, offered and chosen.
    fn notes_mark_region(&self) {
        let Some(sheet) = self.ivars().notes.borrow().clone() else {
            return;
        };
        let Some(editor) = self
            .ivars()
            .editor
            .borrow()
            .clone()
            .filter(|e| e.window.isVisible() && e.view.glyph_name().is_some())
        else {
            sheet.show_error(tr!("Open a glyph in the editor to mark a region on it."));
            return;
        };
        let Some((x, y, width, height)) = sheet.region() else {
            sheet.show_error(tr!(
                "A region needs four numbers: X, Y, width and height greater than 0."
            ));
            return;
        };
        sheet.show_error("");
        editor
            .view
            .set_marked_region(kurbo::Rect::new(x, y, x + width, y + height));
    }

    /// A region was marked on the canvas: offer it, chosen.
    pub fn editor_region_marked(&self) {
        if let (Some(sheet), Some(r)) = (
            self.ivars().notes.borrow().as_ref(),
            self.ivars()
                .editor
                .borrow()
                .as_ref()
                .and_then(|e| e.view.marked_region()),
        ) {
            sheet.show_region(r.x0, r.y0, r.width(), r.height());
        }
        self.refresh_notes_sheet();
        let region = self
            .note_targets()
            .into_iter()
            .map(|(_, t)| t)
            .find(|t| matches!(t, NoteTarget::Region { .. }));
        if let (Some(sheet), Some(region)) = (self.ivars().notes.borrow().as_ref(), region) {
            sheet.select_target(&region);
        }
    }

    fn notes_add(&self) {
        let Some(sheet) = self.ivars().notes.borrow().clone() else {
            return;
        };
        let Some(target) = sheet.chosen_target() else {
            sheet.show_error(tr!(
                "Open a glyph in the editor, or type in the preview, to say what the note is about."
            ));
            return;
        };
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let added = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::notes::add(session.font(), target, &sheet.text(), ACTOR, created)
        };
        let (op, id) = match added {
            Ok((op, note)) => (op, note.id),
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not add the note"), &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    sheet.show_error("");
                    sheet.clear_text();
                    this.set_last_change(&ids::note_added_line(id));
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not add the note"), &e)),
            },
        );
    }

    /// A row was pressed: choose the note and open its glyph.
    /// Edit > History…: the font's changes, newest first, as `history`
    /// lists them, each of which can be undone by itself.
    fn show_history_sheet(&self) {
        if self.ivars().history.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to see its history."));
            return;
        }
        let sheet = HistorySheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().history.borrow_mut() = Some(sheet);
        self.refresh_history_sheet();
    }

    /// Read the latest changes again, as `history` lists them.
    fn refresh_history_sheet(&self) {
        let Some(sheet) = self.ivars().history.borrow().clone() else {
            return;
        };
        let (since, until) = sheet.bounds();
        let cut = since.is_some() || until.is_some();
        let heads = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .map(|session| session.history_between(since, until, crate::history::LISTED));
        match heads {
            Some(Ok((heads, in_range, cursor))) => {
                let rows = heads
                    .iter()
                    .rev()
                    .map(|h| HistoryRow {
                        id: h.id,
                        line: ids::history_line(h.id, &h.summary, &h.actor, h.id <= cursor),
                        at: h.at,
                        applied: h.id <= cursor,
                    })
                    .collect();
                sheet.set_rows(self.mtm(), self, rows, cut, in_range);
            }
            Some(Err(e)) => sheet.show_error(&plain_error(tr!("Could not read the history"), &e)),
            None => {}
        }
    }

    fn history_choose(&self, index: usize) {
        let Some(sheet) = self.ivars().history.borrow().clone() else {
            return;
        };
        if sheet.choose(index).is_some() {
            sheet.show_error("");
            self.refresh_history_sheet();
        }
    }

    /// Undo Back to This Change: `undo --id` on every change in effect from
    /// the newest down to the chosen one.
    fn history_undo(&self) {
        let Some(sheet) = self.ivars().history.borrow().clone() else {
            return;
        };
        let Some(row) = sheet.chosen() else {
            sheet.show_error(tr!("Choose a change in the list to undo it."));
            return;
        };
        if !row.applied {
            sheet.show_error(tr!(
                "This change is undone already. Edit > Redo brings it back."
            ));
            return;
        }
        let id = row.id;
        let back = sheet.back_to_chosen();
        self.edit(
            move |session| session.undo(&back),
            move |this, outcome| match outcome {
                Ok(undone) => {
                    sheet.show_error("");
                    let summary = undone
                        .iter()
                        .find(|e| e.id == id)
                        .map(|e| e.summary.clone())
                        .unwrap_or_default();
                    this.set_last_change(&ids::undid_line(id, &summary));
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not undo"), &e)),
            },
        );
    }

    fn close_history_sheet(&self) {
        let Some(sheet) = self.ivars().history.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    fn notes_choose(&self, index: usize) {
        let Some(sheet) = self.ivars().notes.borrow().clone() else {
            return;
        };
        let Some(row) = sheet.choose(index) else {
            return;
        };
        sheet.show_error("");
        self.refresh_notes_sheet();
        if let Some(glyph) = row.glyph {
            self.open_editor(&glyph);
        }
    }

    /// Reopen or delete the chosen note: one recorded op each.
    fn notes_change(&self, op_for: fn(&loveletter_font::Font, u64) -> loveletter_font::Result<Op>) {
        let Some(sheet) = self.ivars().notes.borrow().clone() else {
            return;
        };
        let Some(row) = sheet.chosen() else {
            sheet.show_error(tr!("Choose a note first."));
            return;
        };
        let op = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            op_for(session.font(), row.id)
        };
        let op = match op {
            Ok(op) => op,
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not change the note"), &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    sheet.show_error("");
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not change the note"), &e)),
            },
        );
    }

    /// Undo That Change: undo exactly the entry that resolved the chosen
    /// note, by its id, as `loveletter undo --id` does. It is refused when
    /// that entry is no longer the latest change.
    /// Resolve with Last Change: `note resolve --by` the newest change in
    /// effect that is not a note's own, made since the chosen note was
    /// written.
    fn notes_resolve(&self) {
        let Some(sheet) = self.ivars().notes.borrow().clone() else {
            return;
        };
        let Some(id) = sheet
            .chosen()
            .filter(|r| r.resolved_by.is_none())
            .map(|r| r.id)
        else {
            sheet.show_error(tr!("Choose an open note to resolve it."));
            return;
        };
        let by = match self.ivars().session.borrow().as_ref() {
            Some(session) => loveletter_font::notes::answering_change_in(session, id),
            None => return,
        };
        let by = match by {
            Ok(Some(by)) => by,
            Ok(None) => {
                sheet.show_error(tr!(
                    "Nothing changed since this note was written: make the change first, then resolve the note."
                ));
                return;
            }
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not resolve the note"), &e));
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
                    sheet.show_error("");
                    this.set_last_change(&ids::note_resolved_by_line(id, by));
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not resolve the note"), &e)),
            },
        );
    }

    fn notes_undo_change(&self) {
        let Some(sheet) = self.ivars().notes.borrow().clone() else {
            return;
        };
        let Some((id, by)) = sheet
            .chosen()
            .and_then(|r| r.resolved_by.map(|by| (r.id, by)))
        else {
            sheet.show_error(tr!(
                "Choose a resolved note to undo the change that answered it."
            ));
            return;
        };
        self.edit(
            move |session| {
                // The note's own resolution sits on top of the change: both
                // are undone, and the note opens again.
                let ids = loveletter_font::notes::undo_answer_in(session, id, by)?;
                session.undo(&ids)
            },
            move |this, outcome| match outcome {
                Ok(undone) => {
                    sheet.show_error("");
                    let summary = undone
                        .iter()
                        .find(|e| e.id == by)
                        .map(|e| e.summary.clone())
                        .unwrap_or_default();
                    this.set_last_change(&ids::undid_line(by, &summary));
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not undo"), &e)),
            },
        );
    }

    /// Font > Check…: every problem and finding, with each row opening its glyph.
    fn show_check_sheet(&self) {
        if self.ivars().check.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to check it."));
            return;
        }
        let sheet = CheckSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().check.borrow_mut() = Some(sheet);
        self.request_check();
    }

    fn close_check_sheet(&self) {
        self.ivars().release_rows.borrow_mut().clear();
        let Some(sheet) = self.ivars().check.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// **Fix** in the Check sheet: run `font review --fix` through the
    /// loveletter command off the main thread, as an agent runs it. Each fix
    /// is its own change, recorded under this window's actor; the window
    /// takes them in as it takes in any agent's edits, and the list follows.
    fn check_fix(&self) {
        if self.ivars().fix_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        if let Some(sheet) = self.ivars().check.borrow().as_ref() {
            sheet.set_fixing(true);
        }
        let task = WriteTask::start(place.path().to_path_buf(), move |_commit, _| {
            place
                .review_fix()
                .map(|run| Some(loveletter_format::Worked::Unchanged(run)))
        });
        *self.ivars().fix_task.borrow_mut() = Some(task);
    }

    /// The tick: once the fixes ran, say how many did, and read the list
    /// again.
    fn poll_fix(&self) {
        let Some(end) = self.poll_write(&self.ivars().fix_task) else {
            return;
        };
        if let Some(sheet) = self.ivars().check.borrow().as_ref() {
            sheet.set_fixing(false);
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
        self.refresh_check_sheet();
        self.after_write();
    }

    /// **Release Check**: read the family as a foundry's gate reads it,
    /// through the loveletter command, off the main thread.
    fn check_release(&self) {
        if self.ivars().release_task.borrow().is_some() {
            return;
        }
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        if let Some(sheet) = self.ivars().check.borrow().as_ref() {
            sheet.set_releasing(true);
        }
        let task = WriteTask::start(place.path().to_path_buf(), move |_commit, _| {
            place
                .release_check()
                .map(|run| Some(loveletter_format::Worked::Unchanged(run)))
        });
        *self.ivars().release_task.borrow_mut() = Some(task);
    }

    /// The tick: once the gate read every style, say what it found and put
    /// its findings at the top of the list.
    fn poll_release(&self) {
        let Some(end) = self.poll_write(&self.ivars().release_task) else {
            return;
        };
        if let Some(sheet) = self.ivars().check.borrow().as_ref() {
            sheet.set_releasing(false);
        }
        match end {
            WriteEnd::Unchanged(run)
            | WriteEnd::Written(loveletter_format::WorkedOut { extra: run, .. }) => {
                self.set_status(&ids::release_check_line(
                    run.findings.len(),
                    run.styles.len(),
                ));
                *self.ivars().release_rows.borrow_mut() = run.check_rows();
                if let Some(sheet) = self.ivars().check.borrow().clone() {
                    sheet.set_rows(self.mtm(), self, &self.check_rows_with_release());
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
        let mut rows = self.ivars().release_rows.borrow().clone();
        rows.extend(self.ivars().check_rows.borrow().iter().cloned());
        rows
    }

    /// The font changed, here or in another process: the list follows, and
    /// the gate's findings, which were of the old build, go.
    fn refresh_check_sheet(&self) {
        self.ivars().release_rows.borrow_mut().clear();
        if self.ivars().check.borrow().is_some() {
            self.request_check();
        }
    }

    /// Font > Proof…: the latest proof and what moved since the one before.
    /// The proof is made now, and again after every change while the sheet is up.
    fn show_proof_sheet(&self) {
        if self.ivars().proof.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to proof it."));
            return;
        }
        let sheet = ProofSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().proof.borrow_mut() = Some(sheet);
        self.request_proof();
    }

    fn close_proof_sheet(&self) {
        let Some(sheet) = self.ivars().proof.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Proof the family as it is now, off the main thread: exactly what
    /// `loveletter font proof` does, or `font proof --against` while the
    /// sheet names a built font.
    fn request_proof(&self) {
        let family = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_format::proof_family(session.store(), session.font(), false)
        };
        let Some(sheet) = self.ivars().proof.borrow().clone() else {
            return;
        };
        let against = sheet
            .against_path()
            .map(|path| loveletter_render::AgainstRequest {
                style: loveletter_compile::built_style_name(&path).ok().flatten(),
                path,
                set: loveletter_compile::reference_setting,
            });
        match family {
            Ok(family) => {
                self.ivars()
                    .proof_job
                    .borrow_mut()
                    .request(loveletter_render::ProofRequest {
                        root: family.root,
                        styles: family.styles,
                        against,
                    });
                sheet.set_busy();
            }
            Err(e) => sheet.show_error(&plain_error(tr!("Could not proof the font"), &e)),
        }
    }

    /// Choose…: the platform's open panel fills the built font field, and
    /// the proof is drawn against it at once.
    fn choose_proof_against(&self) {
        let Some(sheet) = self.ivars().proof.borrow().clone() else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setPrompt(Some(&NSString::from_str(tr!("Proof"))));
        panel.setMessage(Some(&NSString::from_str(tr!(
            "Choose a built font (.ttf, .otf or .ttc) to proof against"
        ))));
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            sheet.set_against_path(&PathBuf::from(path.to_string()));
            self.request_proof();
        }
    }

    /// On the tick: show the proof once it is in.
    fn poll_proof(&self) {
        let Some(shown) = self.ivars().proof_job.borrow_mut().poll() else {
            return;
        };
        let Some(sheet) = self.ivars().proof.borrow().clone() else {
            return;
        };
        match shown {
            Ok(shown) => sheet.show(self.mtm(), self, &shown),
            Err(e) => sheet.show_error(&plain_error(tr!("Could not proof the font"), &e)),
        }
    }

    /// The font changed, here or in another process: the proof follows.
    fn refresh_proof_sheet(&self) {
        if self.ivars().proof.borrow().is_some() {
            self.request_proof();
        }
    }

    /// Font > Hinting Check…: the font is built and hinted from its skeleton
    /// on a background task, and the tick reports the progress. Then the sheet
    /// lists every glyph's zones and stems, with what could not be hinted first.
    fn show_hint_check_sheet(&self) {
        if self.ivars().hint_check.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let job = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .map(|s| (s.font().clone(), s.store().build_path().to_path_buf()));
        let Some((font, source)) = job else {
            self.set_status(tr!("Open or create a font to check its hinting."));
            return;
        };
        // Never check a font that the disk has already moved past.
        self.reload_now();
        let sheet = HintCheckSheet::new(self.mtm(), self, font, source);
        begin_sheet(window, &sheet.window);
        *self.ivars().hint_check.borrow_mut() = Some(sheet);
    }

    fn close_hint_check_sheet(&self) {
        let Some(sheet) = self.ivars().hint_check.borrow_mut().take() else {
            return;
        };
        sheet.cancel();
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// A row pressed: show its glyph's pixels in the preview, and the glyph
    /// in the editor.
    fn open_hint_check_row(&self, index: usize) {
        let glyph = self
            .ivars()
            .hint_check
            .borrow()
            .as_ref()
            .and_then(|s| s.select(index));
        if let Some(glyph) = glyph {
            self.open_editor(&glyph);
        }
    }

    /// Font > Join Check…: a score for every pair of joined letters, worst
    /// first, with each row opening the letter at fault.
    fn show_join_check_sheet(&self) {
        if self.ivars().join_check.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let joined = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .is_some_and(|s| loveletter_font::cursive::is_joined(s.font()));
        if !joined {
            self.set_status(tr!(
                "Open or create a font whose letters join to check its joins."
            ));
            return;
        }
        let sheet = JoinCheckSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().join_check.borrow_mut() = Some(sheet);
        self.refresh_join_check_sheet();
    }

    fn close_join_check_sheet(&self) {
        let Some(sheet) = self.ivars().join_check.borrow_mut().take() else {
            return;
        };
        sheet.cancel_legibility();
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// The font changed: the scores follow, as `font join check` reports them.
    fn refresh_join_check_sheet(&self) {
        let Some(sheet) = self.ivars().join_check.borrow().clone() else {
            return;
        };
        let check = self.ivars().session.try_borrow().ok().and_then(|guard| {
            guard.as_ref().map(|s| {
                loveletter_font::cursive::join_check(s.font(), Some(crate::join_check::ROWS))
                    .map(|check| (check, s.font().clone()))
            })
        });
        match check {
            Some(Ok((check, font))) => {
                sheet.set_check(
                    self.mtm(),
                    self,
                    &check,
                    loveletter_font::JoinState::of(&font).stale(),
                );
                let marks = loveletter_font::join_marks::marks(&font);
                sheet.set_learned(&ids::join_check_marks(&marks));
                sheet.set_can_clear(!marks.marks.is_empty());
                // The recogniser takes seconds, so it reads on its own thread.
                sheet.read_legibility(font);
            }
            Some(Err(e)) => self.set_status(&plain_error(tr!("Join Check"), &e)),
            None => {}
        }
    }

    /// A thumb in Join Check: mark the row's pair good or bad by eye, or
    /// take the mark away, as `font join mark` does; one undo step.
    fn mark_join(&self, index: usize, verdict: loveletter_font::join_marks::JoinVerdict) {
        let Some((left, right)) = self
            .ivars()
            .join_check
            .borrow()
            .as_ref()
            .and_then(|s| s.pair(index))
        else {
            return;
        };
        let op = match self.ivars().session.borrow().as_ref() {
            Some(session) => loveletter_font::join_marks::toggle_op(
                session.font(),
                &left,
                &right,
                verdict,
                session.actor(),
            ),
            None => return,
        };
        let op = match op {
            Ok(op) => op,
            Err(e) => {
                self.set_status(&plain_error(tr!("Join Check"), &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                }
                Err(e) => this.set_status(&plain_error(tr!("Join Check"), &e)),
            },
        );
    }

    /// Connect: lengthen the leaving letter's exit stroke until the row's
    /// pair's ink meets, as `font join connect` does, in one undo step. The
    /// status line gives the pair's score before and after.
    fn connect_join(&self, index: usize) {
        let Some((left, right)) = self
            .ivars()
            .join_check
            .borrow()
            .as_ref()
            .and_then(|s| s.pair(index))
        else {
            return;
        };
        let plan = match self.ivars().session.borrow().as_ref() {
            Some(session) => loveletter_font::cursive::connect(session.font(), &left, &right),
            None => return,
        };
        let plan = match plan {
            Ok(plan) => plan,
            Err(e) => {
                self.set_status(&plain_error(tr!("Could not connect the pair"), &e));
                return;
            }
        };
        let Some(op) = plan.op else {
            self.set_status(&ids::join_already_connected_line(&left, &right));
            return;
        };
        let before = plan.before.score;
        self.edit(
            move |session| {
                session.execute(op)?;
                loveletter_font::cursive::score_pair(session.font(), &left, &right)
                    .map(|after| (left, right, after.score))
            },
            move |this, outcome| match outcome {
                Ok((left, right, after)) => {
                    this.set_last_change(&ids::join_connected_line(&left, &right, before, after));
                    this.refresh();
                }
                Err(e) => this.set_status(&plain_error(tr!("Could not connect the pair"), &e)),
            },
        );
    }

    /// Learn from My Marks: fit the join scores to the marks, as `font join
    /// learn` does, as one undo step. The sheet then reports how closely the
    /// scores agree with the marks, and which other pairs are probably bad too.
    /// Clear Marks: every mark taken away, as `font join marks --clear`
    /// does, in one undo step.
    fn clear_join_marks(&self) {
        self.edit(
            |session| {
                let count = session.font().join_marks.len();
                match loveletter_font::join_marks::clear_op(session.font(), session.actor()) {
                    Some(op) => session.execute(op).map(|_| count),
                    None => Ok(0),
                }
            },
            |this, outcome| match outcome {
                Ok(count) => {
                    this.set_last_change(&ids::join_marks_cleared_line(count));
                    this.refresh();
                }
                Err(e) => this.set_status(&plain_error(tr!("Could not clear the marks"), &e)),
            },
        );
    }

    fn learn_join_marks(&self) {
        let learned = match self.ivars().session.borrow().as_ref() {
            Some(session) => loveletter_font::join_marks::learn(session.font()),
            None => return,
        };
        let failed = |this: &Delegate, e: &Error| {
            let text = plain_error(tr!("Learn from My Marks"), e);
            if let Some(sheet) = this.ivars().join_check.borrow().as_ref() {
                sheet.set_learned(&text);
            }
            this.set_status(&text);
        };
        let learned = match learned {
            Ok(learned) => learned,
            Err(e) => {
                failed(self, &e);
                return;
            }
        };
        let op = Op::SetJoinWeights {
            weights: Some(learned.weights.clone()),
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    if let Some(sheet) = this.ivars().join_check.borrow().as_ref() {
                        sheet.set_learned(&ids::join_check_learned(&learned));
                    }
                }
                Err(e) => failed(this, &e),
            },
        );
    }

    fn open_join_check_row(&self, index: usize) {
        let letter = self
            .ivars()
            .join_check
            .borrow()
            .as_ref()
            .and_then(|s| s.letter(index));
        if let Some(letter) = letter.filter(|g| !g.is_empty()) {
            self.open_editor(&letter);
        }
    }

    fn open_check_row(&self, index: usize) {
        let glyph = self
            .ivars()
            .check
            .borrow()
            .as_ref()
            .and_then(|s| s.glyph(index));
        if let Some(glyph) = glyph.filter(|g| !g.is_empty()) {
            self.open_editor(&glyph);
        }
    }

    /// Font > Compare Characters…: every character beside the same
    /// character in installed fonts, as `font compare` lists them. The
    /// fonts field starts with the fonts that the command tries by default.
    fn show_compare_chars_sheet(&self) {
        if self.ivars().compare_chars.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to compare it."));
            return;
        }
        let fonts = loveletter_compile::installed_copies::COMPARE_FONTS.join(", ");
        let sets: Vec<String> = loveletter_font::template::summaries()
            .map(|t| t.into_iter().map(|t| t.name).collect())
            .unwrap_or_default();
        let sheet = CompareCharsSheet::new(self.mtm(), self, &fonts, &sets);
        begin_sheet(window, &sheet.window);
        *self.ivars().compare_chars.borrow_mut() = Some(sheet);
    }

    /// Font > Blind Reading…: sheets for a reader who reads by eye, and the
    /// score of the reader's answers, as `font reading sheets` and `font
    /// reading score` write and score them. The folder of the last sheets
    /// written is filled in.
    fn show_reading_sheet(&self) {
        if self.ivars().reading.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let folder = self.ivars().reading_folder.borrow().clone();
        let reader = Settings::load().reader;
        let sheet = crate::reading::ReadingSheet::new(
            self.mtm(),
            self,
            folder.as_deref(),
            reader.as_deref(),
        );
        begin_sheet(window, &sheet.window);
        *self.ivars().reading.borrow_mut() = Some(sheet);
    }

    /// Close: the sheet goes. A run under way still writes its sheets, and
    /// its answer is dropped. A read under way stops; the answers that it
    /// saved stay, and the next Read Sheets reads only the other sheets.
    fn close_reading_sheet(&self) {
        if let Some(stop) = self.ivars().reading_stop.borrow_mut().take() {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.ivars().reading_progress.borrow_mut().take();
        self.ivars().reading_task.borrow_mut().take();
        let Some(sheet) = self.ivars().reading.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Choose… in the Blind Reading sheet: the platform's open panel fills
    /// the field that the button serves.
    fn reading_choose(&self, choice: crate::reading::Choice) {
        let Some(sheet) = self.ivars().reading.borrow().clone() else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        let folders = choice.folders();
        // A reference may be a loveletter font kept as a folder or a UFO.
        let reference = choice == crate::reading::Choice::Reference;
        panel.setCanChooseFiles(!folders);
        panel.setCanChooseDirectories(folders || reference);
        panel.setCanCreateDirectories(choice == crate::reading::Choice::Folder);
        panel.setAllowsMultipleSelection(choice.several());
        panel.setPrompt(Some(&NSString::from_str(tr!("Choose"))));
        panel.setMessage(Some(&NSString::from_str(choice.message())));
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let paths: Vec<PathBuf> = panel
            .URLs()
            .iter()
            .filter_map(|url| url.path())
            .map(|p| PathBuf::from(p.to_string()))
            .collect();
        if !paths.is_empty() {
            sheet.set_chosen(choice, &paths);
        }
    }

    /// Write Sheets: `font reading sheets`, run by the loveletter command
    /// off the main thread, as an agent runs it. Nothing in the font changes.
    fn reading_write(&self) {
        if self.ivars().reading_task.borrow().is_some() {
            return;
        }
        let Some(sheet) = self.ivars().reading.borrow().clone() else {
            return;
        };
        let ask = match sheet.sheets_ask() {
            Ok(ask) => ask,
            Err(why) => {
                sheet.set_status(why);
                return;
            }
        };
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        let out = ask.out.clone();
        *self.ivars().reading_folder.borrow_mut() = Some(out.clone());
        sheet.set_busy(true);
        self.ivars().reading_scores.set(false);
        let task = WriteTask::start(place.path().to_path_buf(), move |_commit, _| {
            place.reading_sheets(&ask).map(|run| {
                Some(loveletter_format::Worked::Unchanged(ReadingDone::Written(
                    run, out,
                )))
            })
        });
        *self.ivars().reading_task.borrow_mut() = Some(task);
    }

    /// Score: `font reading score`, run by the loveletter command off the
    /// main thread. It reads the key and the answer files, not the font.
    fn reading_score(&self) {
        if self.ivars().reading_task.borrow().is_some() {
            return;
        }
        let Some(sheet) = self.ivars().reading.borrow().clone() else {
            return;
        };
        let (dirs, font, reference) = match sheet.score_ask() {
            Ok(asked) => asked,
            Err(why) => {
                sheet.set_status(why);
                return;
            }
        };
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        sheet.set_busy(true);
        self.ivars().reading_scores.set(true);
        let task = WriteTask::start(place.path().to_path_buf(), move |_commit, _| {
            place.reading_score(&dirs, &font, &reference).map(|run| {
                Some(loveletter_format::Worked::Unchanged(ReadingDone::Scored(
                    run,
                )))
            })
        });
        *self.ivars().reading_task.borrow_mut() = Some(task);
    }

    /// Read Sheets: `font reading read` on the folder of the sheets, run
    /// by the loveletter command off the main thread with the reader named,
    /// which the settings keep for next time. It reads the key and the
    /// sheets, not the font, and saves the answers beside the sheets as
    /// they come. Close stops it.
    fn reading_read(&self) {
        if self.ivars().reading_task.borrow().is_some() {
            return;
        }
        let Some(sheet) = self.ivars().reading.borrow().clone() else {
            return;
        };
        let (folder, reader) = match sheet.read_ask() {
            Ok(asked) => asked,
            Err(why) => {
                sheet.set_status(why);
                return;
            }
        };
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        // The reader typed is kept, as `settings set reader` keeps it. The
        // settings are a convenience: a failure to save them stops nothing.
        if Settings::load().reader.as_deref() != Some(reader.as_str()) {
            let _ = Settings::update(|s| s.reader = Some(reader.clone()));
        }
        let sheets = ids::reading_sheet_count(&folder);
        *self.ivars().reading_progress.borrow_mut() = Some((folder.clone(), sheets));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        *self.ivars().reading_stop.borrow_mut() = Some(stop.clone());
        sheet.set_busy(true);
        sheet.set_status(&ids::reading_read_progress(
            ids::reading_sheets_answered(&folder),
            sheets,
        ));
        self.ivars().reading_scores.set(false);
        let task = WriteTask::start(place.path().to_path_buf(), move |_commit, _| {
            let done = match place.reading_read(&folder, &reader, &stop)? {
                Some(run) => ReadingDone::Read(run, folder),
                None => ReadingDone::Stopped,
            };
            Ok(Some(loveletter_format::Worked::Unchanged(done)))
        });
        *self.ivars().reading_task.borrow_mut() = Some(task);
    }

    /// The tick: once a run of the Blind Reading sheet ends, show what it
    /// wrote or found, or why it could not. While Read Sheets runs, the
    /// status line counts the sheets that have answers.
    fn poll_reading(&self) {
        let Some(end) = self.poll_write(&self.ivars().reading_task) else {
            if let Some((folder, sheets)) = self.ivars().reading_progress.borrow().as_ref()
                && let Some(sheet) = self.ivars().reading.borrow().as_ref()
            {
                sheet.set_status(&ids::reading_read_progress(
                    ids::reading_sheets_answered(folder),
                    *sheets,
                ));
            }
            return;
        };
        let reading = self.ivars().reading_progress.borrow_mut().take().is_some();
        self.ivars().reading_stop.borrow_mut().take();
        self.ivars().reading_task.borrow_mut().take();
        let Some(sheet) = self.ivars().reading.borrow().clone() else {
            return;
        };
        sheet.set_busy(false);
        let done = match end {
            WriteEnd::Unchanged(done)
            | WriteEnd::Written(loveletter_format::WorkedOut { extra: done, .. }) => done,
            WriteEnd::Failed(e) => {
                let failed = if reading {
                    tr!("Could not read the sheets")
                } else if self.ivars().reading_scores.get() {
                    tr!("Could not score the answers")
                } else {
                    tr!("Could not write the sheets")
                };
                sheet.set_status(&plain_error(failed, &e));
                return;
            }
            WriteEnd::Elsewhere(font) => {
                sheet.set_status(&ids::written_elsewhere_line(&font_label(&font)));
                return;
            }
            WriteEnd::Stopped => return,
        };
        match done {
            ReadingDone::Written(run, out) => sheet.show_written(&run, &out),
            ReadingDone::Scored(run) => sheet.show_score(&run),
            ReadingDone::Read(run, folder) => sheet.show_read(&run, &folder),
            ReadingDone::Stopped => sheet.set_status(ids::reading_read_stopped()),
        }
    }

    /// Show Folder: the folder of the sheets in the Finder.
    fn reading_show_folder(&self) {
        let folder = self
            .ivars()
            .reading
            .borrow()
            .as_ref()
            .and_then(|s| s.written_folder());
        if let Some(folder) = folder {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&folder.display().to_string()));
            objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }

    /// Font > Compare Text…: the window, built once and brought forward,
    /// with a row for every style of the family to start with, as `render
    /// rows` sets them when no row is named. The rows are set at once, and
    /// again after every change, whoever made it.
    fn show_compare_text(&self) {
        let Some((font, styles)) = self.compare_text_font() else {
            self.set_status(tr!("Open or create a font to compare it."));
            return;
        };
        let mtm = self.mtm();
        let kept = self
            .ivars()
            .compare_text
            .borrow()
            .as_ref()
            .map(|w| w.font() == font);
        match kept {
            Some(true) => {
                if let Some(window) = self.ivars().compare_text.borrow().as_ref() {
                    window.follow_styles(&styles);
                }
            }
            Some(false) => {
                if let Some(window) = self.ivars().compare_text.borrow().as_ref() {
                    window.reset_rows(mtm, self, &font, &styles);
                }
            }
            None => {
                let window = CompareTextWindow::new(mtm, self, &font, &styles, &self.proof_text());
                window.window.center();
                *self.ivars().compare_text.borrow_mut() = Some(window);
            }
        }
        if let Some(window) = self.ivars().compare_text.borrow().as_ref() {
            give_keyboard(&window.window);
            hand_back_focus_under_test(mtm);
        }
        self.set_compare_text_rows(true);
    }

    /// The open font, as its designspace or UFO, and its family's styles.
    fn compare_text_font(&self) -> Option<(PathBuf, Vec<String>)> {
        let guard = self.ivars().session.borrow();
        let session = guard.as_ref()?;
        let styles = loveletter_format::family_style_names(session.store(), session.font())
            .unwrap_or_else(|_| vec![session.font().info.style_name.clone()]);
        Some((session.place().path().to_path_buf(), styles))
    }

    /// Add Row: the source that the menu and the value field name, or what
    /// to type first.
    fn add_compare_text_row(&self) {
        {
            let guard = self.ivars().compare_text.borrow();
            let Some(window) = guard.as_ref() else {
                return;
            };
            match window.next_row() {
                Ok(row) => window.add_row(self.mtm(), self, row),
                Err(why) => {
                    window.set_status(why);
                    return;
                }
            }
        }
        self.set_compare_text_rows(true);
    }

    /// Choose…: the platform's open panel fills the value field with a font
    /// file, or a folder that holds a loveletter font.
    fn choose_compare_text_font(&self) {
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(true);
        panel.setPrompt(Some(&NSString::from_str(tr!("Choose"))));
        panel.setMessage(Some(&NSString::from_str(tr!(
            "Choose a font to set the row in: a .designspace, a .ufo, or a built font (.ttf, .otf or .ttc)"
        ))));
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
            && let Some(window) = self.ivars().compare_text.borrow().as_ref()
        {
            window.set_value_path(&PathBuf::from(path.to_string()));
        }
    }

    /// Set the rows through `render rows`, run by the loveletter command off
    /// the main thread, as an agent runs it: at once when `now`, else only
    /// when the text, the size or the rows moved since the last run. One run
    /// at a time: a request during a run sets the rows again when it ends.
    /// Nothing in the font changes.
    fn set_compare_text_rows(&self, now: bool) {
        let asked = {
            let guard = self.ivars().compare_text.borrow();
            let Some(window) = guard.as_ref().filter(|w| w.open()) else {
                return;
            };
            if !now && !window.behind() {
                return;
            }
            window.asked()
        };
        if self.ivars().compare_text_task.borrow().is_some() {
            self.ivars().compare_text_again.set(true);
            return;
        }
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        let guard = self.ivars().compare_text.borrow();
        let Some(window) = guard.as_ref() else {
            return;
        };
        window.ran(asked.clone());
        if asked.text.trim().is_empty() {
            window.set_status(tr!("Type the text to set in every row."));
            return;
        }
        if asked.rows.is_empty() {
            window.clear_picture();
            window.set_status(tr!(
                "Add a row: a style, the font some changes ago, or another font."
            ));
            return;
        }
        let size = match asked.size.parse::<f64>() {
            Ok(size) if size.is_finite() && size > 0.0 => size,
            _ => {
                window.set_status(tr!("Type the size in pixels per em, a number above 0."));
                return;
            }
        };
        // The picture is drawn at the screen's own pixels, so that a row
        // of 48 pixels per em stands 48 points tall and stays sharp.
        let scale = window.window.backingScaleFactor().max(1.0);
        let count = self.ivars().compare_text_pictures.get() + 1;
        self.ivars().compare_text_pictures.set(count);
        // A new name for every picture: an image read is kept by its path.
        let picture = std::env::temp_dir().join(format!(
            "loveletter-rows-{}-{count}.png",
            std::process::id()
        ));
        window.set_status(ids::compare_text_busy());
        drop(guard);
        let task = WriteTask::start(place.path().to_path_buf(), move |_commit, _| {
            place
                .text_rows(&asked.text, &asked.rows, size * scale, &picture)
                .map(|run| {
                    Some(loveletter_format::Worked::Unchanged(ComparedText {
                        run,
                        picture,
                        scale,
                    }))
                })
        });
        *self.ivars().compare_text_task.borrow_mut() = Some(task);
    }

    /// The tick: once `render rows` has run, show its picture and what each
    /// row lacks, then set the rows again if they moved meanwhile.
    fn poll_compare_text(&self) {
        let Some(end) = self.poll_write(&self.ivars().compare_text_task) else {
            return;
        };
        if let Some(window) = self.ivars().compare_text.borrow().as_ref() {
            match end {
                WriteEnd::Unchanged(done)
                | WriteEnd::Written(loveletter_format::WorkedOut { extra: done, .. }) => {
                    let rows = &done.run.rows;
                    let shown: Vec<(&str, &str, &str)> = rows
                        .iter()
                        .map(|r| (r.source.as_str(), r.label.as_str(), r.layout_sha.as_str()))
                        .collect();
                    let lacking: Vec<(&str, &str)> = rows
                        .iter()
                        .filter(|r| !r.missing.is_empty())
                        .map(|r| (r.source.as_str(), r.missing.as_str()))
                        .collect();
                    window.show_picture(
                        &done.picture,
                        done.scale,
                        &ids::compare_text_picture_value(&shown),
                    );
                    window.set_status(&ids::compare_text_status(rows.len(), &lacking));
                }
                WriteEnd::Failed(e) => {
                    window.set_status(&plain_error(tr!("Could not set the rows"), &e));
                }
                WriteEnd::Elsewhere(font) => {
                    window.set_status(&ids::written_elsewhere_line(&font_label(&font)));
                }
                WriteEnd::Stopped => {}
            }
        }
        if self.ivars().compare_text_again.replace(false) {
            self.set_compare_text_rows(true);
        }
    }

    /// The font changed, here or in another process: the rows follow. When
    /// another font is open now, they start again from its styles.
    fn refresh_compare_text(&self) {
        let open = self
            .ivars()
            .compare_text
            .borrow()
            .as_ref()
            .is_some_and(|w| w.open());
        if !open {
            return;
        }
        if let Some((font, styles)) = self.compare_text_font()
            && let Some(window) = self.ivars().compare_text.borrow().as_ref()
        {
            if window.font() == font {
                window.follow_styles(&styles);
            } else {
                window.reset_rows(self.mtm(), self, &font, &styles);
            }
        }
        self.set_compare_text_rows(true);
    }

    /// Another language: the window is built again in it, with the text,
    /// the size and the rows that the person set up.
    fn recaption_compare_text(&self) {
        let Some(old) = self.ivars().compare_text.borrow_mut().take() else {
            return;
        };
        let was_open = old.open();
        let asked = old.asked();
        let font = old.font();
        old.window.close();
        old.clear_picture();
        let Some((_, styles)) = self.compare_text_font() else {
            return;
        };
        let mtm = self.mtm();
        let window = CompareTextWindow::new(mtm, self, &font, &styles, &asked.text);
        window.restore(mtm, self, &asked);
        window.window.center();
        if was_open {
            give_keyboard(&window.window);
            hand_back_focus_under_test(mtm);
        }
        *self.ivars().compare_text.borrow_mut() = Some(window);
        if was_open {
            self.set_compare_text_rows(true);
        }
    }

    fn close_compare_chars_sheet(&self) {
        let Some(sheet) = self.ivars().compare_chars.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// **Compare** in the Compare Characters sheet: run `font compare`
    /// through the loveletter command off the main thread, as an agent runs
    /// it. Nothing in the font changes.
    fn run_compare_chars(&self) {
        if self.ivars().compare_chars_task.borrow().is_some() {
            return;
        }
        let Some(sheet) = self.ivars().compare_chars.borrow().clone() else {
            return;
        };
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        let (fonts, set) = (sheet.fonts(), sheet.set());
        let picture =
            std::env::temp_dir().join(format!("loveletter-compare-{}.png", std::process::id()));
        sheet.set_status(tr!("Comparing\u{2026}"));
        let task = WriteTask::start(place.path().to_path_buf(), move |_commit, _| {
            place
                .compare_characters(&fonts, set.as_deref(), COMPARE_ROWS, &picture)
                .map(|run| Some(loveletter_format::Worked::Unchanged(run)))
        });
        *self.ivars().compare_chars_task.borrow_mut() = Some(task);
    }

    /// The tick: once the command has run, show its rows and its picture.
    fn poll_compare_chars(&self) {
        let Some(end) = self.poll_write(&self.ivars().compare_chars_task) else {
            return;
        };
        let Some(sheet) = self.ivars().compare_chars.borrow().clone() else {
            return;
        };
        match end {
            WriteEnd::Unchanged(run)
            | WriteEnd::Written(loveletter_format::WorkedOut { extra: run, .. }) => {
                let used = run.fonts.iter().filter(|f| f.characters > 0).count();
                sheet.set_status(&ids::compare_chars_status(run.compared, used));
                sheet.set_rows(self.mtm(), self, &run.rows);
                if let Some(file) = &run.sheet {
                    sheet.set_picture(&file.path);
                }
            }
            WriteEnd::Failed(e) => {
                sheet.set_status(&plain_error(tr!("Could not compare the characters"), &e));
            }
            WriteEnd::Elsewhere(font) => {
                sheet.set_status(&ids::written_elsewhere_line(&font_label(&font)));
            }
            WriteEnd::Stopped => {}
        }
    }

    /// Font > Compare With…: the distance to a reference font, in the table
    /// that `font distance --against <ttf>` prints.
    fn show_compare_sheet(&self) {
        if self.ivars().compare.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let proposed = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font to compare it."));
                return;
            };
            session
                .font()
                .target
                .as_ref()
                .and_then(|t| t.reference.clone())
                .map(PathBuf::from)
                .unwrap_or_default()
        };
        let sheet = CompareSheet::new(self.mtm(), self, &proposed);
        begin_sheet(window, &sheet.window);
        *self.ivars().compare.borrow_mut() = Some(sheet);
    }

    fn close_compare_sheet(&self) {
        let Some(sheet) = self.ivars().compare.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Choose…: the platform's open panel fills the reference field.
    fn choose_compare_path(&self) {
        let Some(sheet) = self.ivars().compare.borrow().clone() else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setPrompt(Some(&NSString::from_str(tr!("Compare"))));
        panel.setMessage(Some(&NSString::from_str(tr!(
            "Choose a built font (.ttf, .otf or .ttc)"
        ))));
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            sheet.set_path(&PathBuf::from(path.to_string()));
        }
    }

    /// Compare: exactly what `font distance --against <path>` reports, with
    /// the target's weights, laid out one axis per line.
    fn run_compare(&self) {
        let Some(sheet) = self.ivars().compare.borrow().clone() else {
            return;
        };
        let reference = sheet.path();
        if reference.as_os_str().is_empty() {
            sheet.show_error(tr!("Name the built font to compare against."));
            return;
        }
        let text = self.proof_text();
        let outcome = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            distance_table(session.font(), &reference).and_then(|table| {
                let font = session.font();
                let proof = loveletter_compile::proof_against(
                    font,
                    &text,
                    &reference,
                    &SceneOptions::SHAPE,
                    &[],
                    None,
                )?;
                let ours = layout_sha(font, &layout_text(font, &text));
                let value = ids::proof_value(&ours, &proof.their_layout_sha);
                Ok((table, proof.scene, value))
            })
        };
        match outcome {
            Ok((table, scene, value)) => {
                sheet.show_error("");
                sheet.set_table(&table);
                sheet.set_proof(Some(scene), &value);
            }
            Err(e) => {
                sheet.set_proof(None, "-");
                sheet.show_error(&plain_error(tr!("Could not compare"), &e));
            }
        }
    }

    /// The text that the compare proof sets: the preview's text, or the
    /// preview's default when the field is empty, because `render text` needs a word.
    fn proof_text(&self) -> String {
        let text = self
            .ivars()
            .preview_text
            .get()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        if text.is_empty() {
            ids::PREVIEW_DEFAULT_TEXT.to_owned()
        } else {
            text
        }
    }

    /// Work out the score on a background thread. It builds the font for the
    /// shaping proofs, which takes too long for the main thread. Only one
    /// score runs at a time; a change during a run queues one more.
    fn queue_score(&self) {
        if self.ivars().score_pending.borrow().is_some() {
            self.ivars().score_dirty.set(true);
            return;
        }
        let job = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let font =
                loveletter_font::timing::timed("app: score font clone", || session.font().clone());
            let source = session.store().build_path().to_path_buf();
            move || loveletter_compile::score(&font, &source, None, None)
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        *self.ivars().score_pending.borrow_mut() = Some(rx);
        self.ivars().score_dirty.set(false);
        if self.ivars().last_score.borrow().is_none() {
            self.set_score(ids::score_pending());
        }
    }

    /// The tick's work for the score: show the line when it arrives.
    fn poll_score(&self) {
        let result = match self.ivars().score_pending.borrow().as_ref() {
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
        *self.ivars().score_pending.borrow_mut() = None;
        match result {
            Ok(score) => {
                self.set_score(&score.line);
                *self.ivars().last_score.borrow_mut() = Some(score);
            }
            Err(e) => self.set_score(&plain_error(tr!("Could not score the font"), &e)),
        }
        if self.ivars().score_dirty.get() {
            self.queue_score();
        }
    }

    fn set_score(&self, text: &str) {
        if let Some(label) = self.ivars().score_label.get() {
            label.setStringValue(&NSString::from_str(text));
        }
    }

    fn close_masters_sheet(&self) {
        let Some(sheet) = self.ivars().masters.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Font > Spacing & Kerning…: one window for a glyph's sidebearings and a
    /// pair's kern, each committing the same op that the CLI commits.
    fn show_spacing_sheet(&self) {
        if self.ivars().spacing.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let (glyph, left, right, kerning_state) = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            let glyph = self
                .ivars()
                .editor_field
                .get()
                .map(|f| f.stringValue().to_string())
                .unwrap_or_default();
            let font = session.font();
            let (left, right) = font
                .glyph(glyph.trim())
                .ok()
                .and_then(|g| loveletter_font::sidebearings_of(font, g).ok().flatten())
                // Rounded to the tenth, as `glyph measure` reports them: the raw
                // bounds carry float noise like 0.0119 that nobody typed.
                .map_or((String::new(), String::new()), |(l, r)| {
                    let tenth = |v: f64| trim_number((v * 10.0).round() / 10.0);
                    (tenth(l), tenth(r))
                });
            (glyph, left, right, ids::kerning_state_line(session.font()))
        };
        let sheet = crate::spacing::show(
            self.mtm(),
            self,
            window,
            &glyph,
            &left,
            &right,
            &kerning_state,
        );
        *self.ivars().spacing.borrow_mut() = Some(sheet);
    }

    fn close_spacing_sheet(&self) {
        let Some(sheet) = self.ivars().spacing.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Run a spacing op and, on success, close the sheet and refresh. When
    /// the op is refused, `failed` names what could not be done.
    fn spacing_execute(&self, op: Op, failed: &str) {
        let Some(sheet) = self.ivars().spacing.borrow().clone() else {
            return;
        };
        let failed = failed.to_owned();
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_spacing_sheet();
                    this.refresh();
                    this.show_rekern();
                }
                Err(e) => sheet.show_error(&plain_error(&failed, &e)),
            },
        );
    }

    fn spacing_set_sidebearings(&self) {
        let Some(sheet) = self.ivars().spacing.borrow().clone() else {
            return;
        };
        let glyph = sheet.glyph_name().trim().to_owned();
        let (left, right) = sheet.sidebearing_fields();
        let number = |s: &str| -> loveletter_font::Result<Option<f64>> {
            let t = s.trim();
            if t.is_empty() {
                return Ok(None);
            }
            t.parse::<f64>().map(Some).map_err(|_| {
                loveletter_font::Error::new(
                    loveletter_font::ErrorCode::Validation,
                    trf!("`{}` is not a number", t),
                )
            })
        };
        match (number(&left), number(&right)) {
            (Ok(left), Ok(right)) => self.spacing_execute(
                Op::SetSidebearings { glyph, left, right },
                tr!("Could not set the sidebearings"),
            ),
            (Err(e), _) | (_, Err(e)) => sheet.show_error(&plain_error(tr!("Could not space"), &e)),
        }
    }

    fn spacing_load_kern(&self) {
        let Some(sheet) = self.ivars().spacing.borrow().clone() else {
            return;
        };
        let (left, right, _) = sheet.pair_fields();
        let (left, right) = (left.trim(), right.trim());
        // The pair's kern as `kern get` reads it, and why it is kerned that
        // way, as `kern explain` reports it.
        let (value, why) = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            (
                loveletter_font::kern_value(session.font(), left, right),
                loveletter_font::explain_pair(session.font(), left, right),
            )
        };
        sheet.set_kern(&trim_number(value));
        match why {
            Ok(why) => {
                sheet.show_error("");
                sheet.show_explanation(Some((
                    &loveletter_ui_text::message(&why.because),
                    &loveletter_ui_text::message(&why.in_font),
                    &why.next
                        .as_deref()
                        .map(loveletter_ui_text::message)
                        .unwrap_or_default(),
                )));
            }
            Err(e) => {
                sheet.show_explanation(None);
                sheet.show_error(&plain_error(tr!("Could not read the pair"), &e));
            }
        }
    }

    fn spacing_set_kern(&self) {
        let Some(sheet) = self.ivars().spacing.borrow().clone() else {
            return;
        };
        let (left, right, kern) = sheet.pair_fields();
        match kern.trim().parse::<f64>() {
            Ok(value) => match self.hand_pair_change(left.trim(), right.trim(), value) {
                Ok(Some(op)) => self.spacing_execute(op, tr!("Could not set the kern")),
                Ok(None) => {}
                Err(e) => sheet.show_error(&plain_error(tr!("Could not set the kern"), &e)),
            },
            Err(_) => sheet.show_error(tr!("Kern must be a number.")),
        }
    }

    /// A pair set by hand, as `kern set` makes it, as one change. It holds the
    /// pair itself. In a font whose kerning does not follow a voice fitted
    /// from its hand pairs, it also holds a note for each pair of the same
    /// kind that the value suggests should move. A side that names a kerning
    /// class which is gone is refused here with the way out, instead of
    /// setting an entry that reaches nothing. `None` without a font.
    fn hand_pair_change(
        &self,
        left: &str,
        right: &str,
        value: f64,
    ) -> loveletter_font::Result<Option<Op>> {
        let guard = self.ivars().session.borrow();
        let Some(session) = guard.as_ref() else {
            return Ok(None);
        };
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let (mut ops, _) = loveletter_font::hand_pair_ops(
            session.font(),
            left,
            right,
            value,
            session.actor(),
            created,
        )?;
        Ok(Some(if ops.len() == 1 {
            ops.remove(0)
        } else {
            Op::Batch {
                label: Some(format!("kern {left} {right} = {value}")),
                ops,
            }
        }))
    }

    fn spacing_clear_kern(&self) {
        let Some(sheet) = self.ivars().spacing.borrow().clone() else {
            return;
        };
        let (left, right, _) = sheet.pair_fields();
        // As with `kern delete`: a pair that the measure kerned stays at 0 by hand.
        let op = match self.ivars().session.borrow().as_ref() {
            Some(session) => {
                loveletter_font::clear_pair_op(session.font(), left.trim(), right.trim()).0
            }
            None => return,
        };
        self.spacing_execute(op, tr!("Could not clear the kern"));
    }

    fn refresh_masters_sheet(&self) {
        let Some(sheet) = self.ivars().masters.borrow().clone() else {
            return;
        };
        let (axes, list) = self.masters_lines();
        sheet.set_list(&list);
        if sheet.axes_text().trim().is_empty() {
            sheet.set_axes_text(&axes);
        }
    }

    /// Run one font-level op from the masters sheet; refusals appear in the sheet.
    fn masters_op(&self, op: Op, done: &str, failed: &str) {
        let (done, failed) = (done.to_owned(), failed.to_owned());
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    if let Some(sheet) = this.ivars().masters.borrow().clone() {
                        sheet.show_error("");
                    }
                    this.set_last_change(&done);
                    this.refresh();
                }
                Err(e) => {
                    if let Some(sheet) = this.ivars().masters.borrow().clone() {
                        sheet.show_error(&plain_error(&failed, &e));
                    }
                }
            },
        );
    }

    fn masters_set_axes(&self) {
        let Some(sheet) = self.ivars().masters.borrow().clone() else {
            return;
        };
        let mut axes = Vec::new();
        for line in sheet.axes_text().lines().filter(|l| !l.trim().is_empty()) {
            match ids::parse_axis_line(line) {
                Some((name, tag, minimum, default, maximum)) => axes.push(loveletter_font::Axis {
                    name,
                    tag,
                    minimum,
                    default,
                    maximum,
                }),
                None => {
                    sheet.show_error(&trf!("Could not read the axis `{}`. Write it as: name tag minimum default maximum, like `Weight wght 400 400 700`.", line.trim()));
                    return;
                }
            }
        }
        let count = axes.len();
        self.masters_op(
            Op::SetAxes { axes },
            &trf!("Set {} axes", count),
            tr!("Could not set the axes"),
        );
    }

    fn master_set(&self) {
        let Some(sheet) = self.ivars().masters.borrow().clone() else {
            return;
        };
        let (name, location, pen_width) = sheet.master_fields();
        let name = name.trim().to_owned();
        if name.is_empty() {
            sheet.show_error(tr!("Give the master a name, like Bold."));
            return;
        }
        let Some(location) = ids::parse_location_line(&location) else {
            sheet.show_error(tr!(
                "Write the location as axis and value, like `Weight 700`."
            ));
            return;
        };
        let Ok(width) = pen_width.trim().parse::<f64>() else {
            sheet.show_error(tr!("Write the pen width as a number, like 130."));
            return;
        };
        let style = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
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
        );
    }

    fn master_remove(&self) {
        let Some(sheet) = self.ivars().masters.borrow().clone() else {
            return;
        };
        let (name, _, _) = sheet.master_fields();
        let name = name.trim().to_owned();
        if name.is_empty() {
            sheet.show_error(tr!("Name the master to remove."));
            return;
        }
        self.masters_op(
            Op::RemoveMaster { name: name.clone() },
            &trf!("Removed master {}", name),
            tr!("Could not remove the master"),
        );
    }

    /// Font > Metrics…: the sheet, with its fields empty, so that an empty
    /// field keeps the current value.
    fn show_metrics_sheet(&self) {
        if self.ivars().metrics.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to set its metrics."));
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = MetricsSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().metrics.borrow_mut() = Some(sheet);
    }

    fn close_metrics_sheet(&self) {
        let Some(sheet) = self.ivars().metrics.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Apply: the filled fields, and the current values where a field is
    /// empty, as one `Op::SetMetrics`.
    fn apply_metrics(&self) {
        let Some(sheet) = self.ivars().metrics.borrow().clone() else {
            return;
        };
        let metrics = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let m = &session.font().metrics;
            Metrics {
                upm: parse_optional::<u16>(&sheet.upm.stringValue().to_string()).unwrap_or(m.upm),
                ascender: parse_optional::<f64>(&sheet.ascender.stringValue().to_string())
                    .unwrap_or(m.ascender),
                descender: parse_optional::<f64>(&sheet.descender.stringValue().to_string())
                    .unwrap_or(m.descender),
                x_height: parse_optional::<f64>(&sheet.x_height.stringValue().to_string())
                    .unwrap_or(m.x_height),
                cap_height: parse_optional::<f64>(&sheet.cap_height.stringValue().to_string())
                    .unwrap_or(m.cap_height),
                italic_angle: parse_optional::<f64>(&sheet.italic_angle.stringValue().to_string())
                    .unwrap_or(m.italic_angle),
            }
        };
        let remap = sheet.remap.state() == objc2_app_kit::NSControlStateValueOn;
        let op = match self.ivars().session.borrow().as_ref() {
            // As with `font set-metrics --remap`: the glyphs move with the lines.
            Some(session) if remap => loveletter_font::remap::remap_op(session.font(), &metrics),
            Some(_) => Ok(Op::SetMetrics { metrics }),
            None => return,
        };
        let op = match op {
            Ok(op) => op,
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not set the metrics"), &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_metrics_sheet();
                    this.refresh();
                    this.show_rekern();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not set the metrics"), &e)),
            },
        );
    }

    /// Font > Compose Ligatures…: the sheet, proposing `f`.
    fn show_compose_sheet(&self) {
        if self.ivars().compose.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to compose its ligatures."));
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = ComposeSheet::new(self.mtm(), self, "f");
        begin_sheet(window, &sheet.window);
        *self.ivars().compose.borrow_mut() = Some(sheet);
    }

    fn close_compose_sheet(&self) {
        let Some(sheet) = self.ivars().compose.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Compose: what `font add-ligatures --compose <letter>` does, as one
    /// undo step. The status row reports how many were composed and what was skipped.
    fn apply_compose(&self) {
        let Some(sheet) = self.ivars().compose.borrow().clone() else {
            return;
        };
        let lead = sheet.letter.stringValue().to_string().trim().to_owned();
        if lead.is_empty() {
            sheet.show_error(tr!("Name the letter whose ligatures to compose."));
            return;
        }
        let composed = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::compose::compose_ligatures(session.font(), &lead)
        };
        let composition = match composed {
            Ok(composition) => composition,
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not compose the ligatures"), &e));
                return;
            }
        };
        let op = composition.op.clone();
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_compose_sheet();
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
                }
                Err(e) => {
                    sheet.show_error(&plain_error(tr!("Could not compose the ligatures"), &e));
                }
            },
        );
    }

    /// Glyph > Compose from Structure…: the sheet, proposing the structure
    /// that the field's glyph remembers.
    fn show_structure_sheet(&self) {
        if self.ivars().structure.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let remembered = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().glyphs.get(&name).and_then(|g| g.structure.clone()))
            .unwrap_or_default();
        let sheet = crate::compose_structure::StructureSheet::new(self.mtm(), self, &remembered);
        begin_sheet(window, &sheet.window);
        *self.ivars().structure.borrow_mut() = Some((sheet, name));
    }

    fn close_structure_sheet(&self) {
        let Some((sheet, _)) = self.ivars().structure.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Compose: what `glyph compose <name> --ids <structure> --redraw` does,
    /// as one undo step. The status row reports what was composed, and what
    /// was squeezed because a form was missing.
    fn apply_structure(&self) {
        let Some((sheet, glyph)) = self.ivars().structure.borrow().clone() else {
            return;
        };
        let text = sheet.structure.stringValue().to_string().trim().to_owned();
        if text.is_empty() {
            sheet.show_error(tr!("Write the structure to compose from, e.g. ⿰氵每."));
            return;
        }
        let composed = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::han_compose::compose_glyph(session.font(), &glyph, &text, true)
                .and_then(|c| {
                    if c.composed.status
                        == loveletter_font::han_compose::ComposeStatus::MissingParts
                    {
                        return Err(loveletter_font::han_compose::missing_parts_error(
                            &c.composed,
                        ));
                    }
                    Ok(c)
                })
        };
        let failed = |this: &Delegate, sheet: &crate::compose_structure::StructureSheet, e| {
            let _ = this;
            sheet.show_error(&plain_error(
                tr!("Could not compose from the structure"),
                &e,
            ));
        };
        let (op, composed) = match composed {
            Ok(c) => (c.op.clone(), c.composed),
            Err(e) => {
                failed(self, &sheet, e);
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
                    this.close_structure_sheet();
                    this.refresh();
                    if composed.status == loveletter_font::han_compose::ComposeStatus::Unchanged {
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
                }
                Err(e) => failed(this, &sheet, e),
            },
        );
    }

    /// Glyph > Copy From Font…: the sheet, proposing the field's glyph.
    fn show_copy_sheet(&self) {
        if self.ivars().copy.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to copy a glyph into it."));
            return;
        }
        let glyph = self
            .ivars()
            .editor_field
            .get()
            .map(|f| f.stringValue().to_string().trim().to_owned())
            .unwrap_or_default();
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = CopySheet::new(self.mtm(), self, &glyph);
        begin_sheet(window, &sheet.window);
        *self.ivars().copy.borrow_mut() = Some(sheet);
    }

    fn close_copy_sheet(&self) {
        let Some(sheet) = self.ivars().copy.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// File > Import Font…: the sheet.
    fn show_import_sheet(&self) {
        if self.ivars().import_sheet.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = ImportSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().import_sheet.borrow_mut() = Some(sheet);
    }

    fn close_import_sheet(&self) {
        let Some(sheet) = self.ivars().import_sheet.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    fn choose_import_path(&self) {
        let Some(sheet) = self.ivars().import_sheet.borrow().clone() else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setPrompt(Some(&NSString::from_str(tr!("Choose"))));
        panel.setMessage(Some(&NSString::from_str(tr!(
            "Choose a .ttf, .otf or .ttc file"
        ))));
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            sheet.set_path(&PathBuf::from(path.to_string()));
        }
    }

    fn choose_import_out(&self) {
        let Some(sheet) = self.ivars().import_sheet.borrow().clone() else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(false);
        panel.setCanChooseDirectories(true);
        panel.setCanCreateDirectories(true);
        panel.setPrompt(Some(&NSString::from_str(tr!("Choose"))));
        panel.setMessage(Some(&NSString::from_str(tr!(
            "Choose a folder for the new font"
        ))));
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            sheet.set_out(&PathBuf::from(path.to_string()));
        }
    }

    /// Import: what `font import-ttf <path> --out <dir>` does, off the main
    /// thread. The sheet reports that it is importing, and Cancel calls the
    /// import off. The tick opens the new font when it is written.
    fn apply_import(&self) {
        let Some(sheet) = self.ivars().import_sheet.borrow().clone() else {
            return;
        };
        let path = sheet.path();
        if path.as_os_str().is_empty() {
            sheet.show_error(tr!("Choose the font file to import."));
            return;
        }
        let out = sheet.out();
        if out.as_os_str().is_empty() {
            sheet.show_error(tr!("Choose where the new font goes."));
            return;
        }
        let family = sheet.family.stringValue().to_string().trim().to_owned();
        let style = sheet.style.stringValue().to_string().trim().to_owned();
        *self.ivars().import_task.borrow_mut() =
            Some(loveletter_font::BackgroundTask::start(move |cancelled| {
                loveletter_compile::import_ttf_to(
                    &path,
                    &out,
                    (!family.is_empty()).then_some(family.as_str()),
                    (!style.is_empty()).then_some(style.as_str()),
                    0,
                    cancelled,
                )
            }));
        sheet.show_progress(tr!("Importing\u{2026}"));
        sheet.set_busy(true);
    }

    /// The tick: an import that finished opens its font; for one that
    /// failed, the sheet shows why.
    fn poll_import(&self) {
        let polled = match self.ivars().import_task.borrow().as_ref() {
            Some(task) => task.poll(),
            None => return,
        };
        let outcome = match polled {
            loveletter_font::Polled::Running => return,
            loveletter_font::Polled::Done(outcome) => outcome,
            loveletter_font::Polled::Stopped => Ok(None),
        };
        self.ivars().import_task.borrow_mut().take();
        let sheet = self.ivars().import_sheet.borrow().clone();
        if let Some(sheet) = &sheet {
            sheet.set_busy(false);
        }
        match outcome {
            Ok(Some(imported)) => {
                self.close_import_sheet();
                self.open_path(&imported.designspace);
                self.set_last_change(&ids::imported_line(imported.glyphs, imported.pairs));
            }
            Ok(None) => {
                if let Some(sheet) = &sheet {
                    sheet.show_progress(tr!("Import cancelled"));
                }
            }
            Err(e) => {
                if let Some(sheet) = &sheet {
                    sheet.show_error(&plain_error(tr!("Could not import the font"), &e));
                }
            }
        }
    }

    /// Cancel in the Import sheet: call a running import off and keep the
    /// sheet, or else close the sheet.
    fn cancel_import(&self) {
        if let Some(task) = self.ivars().import_task.borrow_mut().take() {
            task.cancel();
            if let Some(sheet) = self.ivars().import_sheet.borrow().as_ref() {
                sheet.show_progress(tr!("Import cancelled"));
                sheet.set_busy(false);
            }
            return;
        }
        self.close_import_sheet();
    }

    /// Font > Kerning Check…: the sheet, opened on the most useful look.
    fn show_kerning_check(&self) {
        if self.ivars().kerning_check.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        // What kerning kept of the font's glyphs and pairs, loaded into
        // memory before the first queue is asked for, so that a font that
        // was kerned before is not read all over again.
        if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
            session.warm_kerning();
        }
        // The word lists as the font sets them, read once, because they do
        // not change while a font is being checked.
        let texts = match self.ivars().session.borrow().as_ref() {
            Some(session) => {
                loveletter_font::text_pairs(session.font(), &loveletter_font::Reading::MIXED)
            }
            None => {
                self.set_status(tr!("Open or create a font first."));
                return;
            }
        };
        // The arrow keys move the kern as Tighter and Looser do. The sheet
        // holds the delegate through this for as long as it is up.
        let this = self.retain();
        let sheet = KerningCheckSheet::new(
            self.mtm(),
            self,
            Box::new(move |by| this.nudge_kerning_check(by)),
        );
        // SAFETY: the delegate outlives the sheet and its field; AppKit
        // keeps the delegate unretained, as it does the preview field's.
        unsafe {
            sheet
                .value_field()
                .setDelegate(Some(ProtocolObject::from_ref(self)))
        };
        begin_sheet(window, &sheet.window);
        // The keyboard starts on the sheet itself, not in the number field.
        // The arrow keys then move the kern, so the hand stays on the keys
        // while the eye stays on the words.
        if let Some(content) = sheet.window.contentView() {
            sheet.window.makeFirstResponder(Some(&content));
        }
        *self.ivars().kerning_check.borrow_mut() = Some(KerningCheckSitting {
            sheet,
            texts,
            look: None,
            kerned: false,
            skipped: Vec::new(),
            drawn: String::new(),
        });
        self.load_kerning_check();
    }

    fn close_kerning_check(&self) {
        let Some(sitting) = self.ivars().kerning_check.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sitting.sheet.window);
        }
        sitting.sheet.window.orderOut(None);
    }

    /// The Kerning Check reads the font again, if it is up.
    fn refresh_kerning_check(&self) {
        if self.ivars().kerning_check.borrow().is_some() {
            self.load_kerning_check();
        }
    }

    /// Read the font as it is now and show the first look that was not
    /// skipped, or report that there is none. This runs when the sheet opens
    /// and whenever the font changes: an answer given here, an undo, or a
    /// change that another process made.
    fn load_kerning_check(&self) {
        self.read_kerning_check(true);
    }

    fn read_kerning_check(&self, again: bool) {
        let read = {
            let sitting = self.ivars().kerning_check.borrow();
            let Some(sitting) = sitting.as_ref() else {
                return;
            };
            self.ivars().session.borrow().as_ref().map(|session| {
                let font = session.font();
                loveletter_font::kern_check_in(font, &sitting.texts, sitting.skipped.len() + 1)
                    .map(|check| (check, voice_line_of(font), ids::kerning_state_line(font)))
                    .and_then(|read| {
                        let collisions = loveletter_font::hand_collisions(font)?;
                        Ok((read, ids::kerning_check_collisions_line(&collisions)))
                    })
            })
        };
        let mut guard = self.ivars().kerning_check.borrow_mut();
        let Some(sitting) = guard.as_mut() else {
            return;
        };
        let ((check, voice, state), collisions) = match read {
            Some(Ok(read)) => read,
            Some(Err(e)) => {
                sitting.look = None;
                sitting.sheet.show_nothing("");
                sitting
                    .sheet
                    .show_error(&plain_error(tr!("Could not read the pairs to check"), &e));
                return;
            }
            // The font was closed under the sheet.
            None => {
                sitting.look = None;
                sitting
                    .sheet
                    .show_nothing(tr!("Open or create a font first."));
                return;
            }
        };
        let look = check
            .pairs
            .iter()
            .find(|look| {
                !sitting
                    .skipped
                    .iter()
                    .any(|(l, r)| *l == look.answer.left && *r == look.answer.right)
            })
            .cloned();
        // Every remaining look was skipped, so they all come round again.
        if look.is_none() && again && !sitting.skipped.is_empty() {
            sitting.skipped.clear();
            drop(guard);
            return self.read_kerning_check(false);
        }
        sitting
            .sheet
            .show_standing(&ids::kerning_check_progress_line(&check), &voice, &state);
        sitting.sheet.show_collisions(&collisions);
        sitting.kerned = check.kerned;
        let Some(look) = look else {
            sitting.look = None;
            sitting
                .sheet
                .show_nothing(&ids::kerning_check_empty_line(&check));
            return;
        };
        sitting.sheet.show_error("");
        sitting.sheet.show_look(&look, check.kerned);
        sitting.look = Some(look);
        drop(guard);
        self.draw_kerning_check();
    }

    /// Draw the pair and its words with the kern in the field, on a copy
    /// of the font: nothing is recorded until Accept.
    fn draw_kerning_check(&self) {
        let mut guard = self.ivars().kerning_check.borrow_mut();
        let Some(sitting) = guard.as_mut() else {
            return;
        };
        let typed = sitting.sheet.value_text();
        sitting.drawn.clone_from(&typed);
        let Some(look) = sitting.look.clone() else {
            return;
        };
        sitting.sheet.show_alike(&look, sitting.kerned);
        // A number that can be read again clears the message about the last one.
        if kern_number(&typed).is_some() {
            sitting.sheet.show_error("");
        }
        let (left, right) = sitting.sides(&look);
        let scenes = self.ivars().session.borrow().as_ref().map(|session| {
            let mut font = session.font().clone();
            if let Some(value) = kern_number(&typed) {
                // A kern that the font refuses is simply not drawn; Accept
                // explains why.
                let _ = loveletter_font::apply(
                    &mut font,
                    &Op::SetKern {
                        left,
                        right,
                        value: Some(value),
                        by_hand: true,
                    },
                );
            }
            let scene = |text: &str| {
                text_scene(&font, &layout_text(&font, text), &SceneOptions::SHAPE).ok()
            };
            (scene(&look.text), scene(&look.words.join(" ")))
        });
        let (pair, words) = scenes.unwrap_or((None, None));
        sitting.sheet.draw(&look, pair, words);
    }

    /// A number set in the Kerning Check's field from outside the field
    /// editor (accessibility, scripts) posts no notification, so the tick
    /// draws the look with it.
    fn follow_kerning_check_field(&self) {
        let behind = self
            .ivars()
            .kerning_check
            .borrow()
            .as_ref()
            .is_some_and(|s| s.look.is_some() && s.sheet.value_text() != s.drawn);
        if behind {
            self.draw_kerning_check();
        }
    }

    /// Tighter, Looser and the arrow keys: move the kern being tried.
    fn nudge_kerning_check(&self, by: f64) {
        {
            let guard = self.ivars().kerning_check.borrow();
            let Some(sitting) = guard.as_ref() else {
                return;
            };
            let Some(shown) = sitting.look.as_ref().map(|look| look.kern) else {
                return;
            };
            let from = kern_number(&sitting.sheet.value_text()).unwrap_or(shown);
            sitting.sheet.set_value_text(&trim_number(from + by));
        }
        self.draw_kerning_check();
    }

    /// Accept: set the kern in the field by hand on the look's sides (or on
    /// its two glyphs), as `kern set` does, as one undo step. The font
    /// changed, so the sheet reads it again and the next look comes up.
    fn accept_kerning_check(&self) {
        let (sheet, sides, typed) = {
            let guard = self.ivars().kerning_check.borrow();
            let Some(sitting) = guard.as_ref() else {
                return;
            };
            let Some(look) = sitting.look.as_ref() else {
                return;
            };
            (
                sitting.sheet.clone(),
                sitting.sides(look),
                sitting.sheet.value_text(),
            )
        };
        let Some(value) = kern_number(&typed) else {
            sheet.show_error(tr!("Kern must be a number."));
            return;
        };
        let op = match self.hand_pair_change(&sides.0, &sides.1, value) {
            Ok(Some(op)) => op,
            Ok(None) => return,
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not record the answer"), &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_rekern();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not record the answer"), &e)),
            },
        );
    }

    /// Hand Back Colliding Pairs: every pair set by hand whose ink collides
    /// in this style goes back to the measure, as `kern delete --colliding`
    /// does, as one undo step. The font changed, so the sheet reads it again.
    fn hand_back_colliding_pairs(&self) {
        let Some(sheet) = self
            .ivars()
            .kerning_check
            .borrow()
            .as_ref()
            .map(|sitting| sitting.sheet.clone())
        else {
            return;
        };
        let op = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            match loveletter_font::hand_collisions(session.font()) {
                Ok(collisions) => loveletter_font::hand_back_ops(session.font(), &collisions),
                Err(e) => {
                    sheet.show_error(&plain_error(tr!("Could not hand the pairs back"), &e));
                    return;
                }
            }
        };
        // Nothing collides any more (another process got there first).
        let Some(op) = op else {
            sheet.show_collisions("");
            return;
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_rekern();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not hand the pairs back"), &e)),
            },
        );
    }

    /// Skip: show the next look, and record nothing for this one. A skipped
    /// look does not come back until the sheet is closed.
    fn skip_kerning_check(&self) {
        {
            let mut guard = self.ivars().kerning_check.borrow_mut();
            let Some(sitting) = guard.as_mut() else {
                return;
            };
            let Some(sides) = sitting
                .look
                .as_ref()
                .map(|look| (look.answer.left.clone(), look.answer.right.clone()))
            else {
                return;
            };
            sitting.skipped.push(sides);
        }
        self.load_kerning_check();
    }

    /// The voice that the Voice sheet shows, and where it comes from: what
    /// `kern voice show` prints. That is the voice set on the font, else the
    /// one fitted from its hand pairs, else the measure's own.
    fn voice_now(&self) -> Option<(loveletter_font::Voice, String)> {
        let guard = self.ivars().session.borrow();
        let (voice, source) = effective_voice_of(guard.as_ref()?.font());
        Some((voice, ids::voice_line(source)))
    }

    /// Who kerned the hand pairs, as `kern marks` lists them, and whether a
    /// pair that an agent kerned waits for the person.
    fn voice_marks_now(&self) -> (String, bool) {
        let guard = self.ivars().session.borrow();
        let Some(session) = guard.as_ref() else {
            return (String::new(), false);
        };
        let marks = loveletter_font::kern_marks::kern_marks(session.font());
        (ids::voice_marks_line(&marks), marks.kept_apart > 0)
    }

    /// Teach the Voice: `kern marks --teach` marks every pair that an agent
    /// kerned as the person's, in one undo step. The sheet then shows the
    /// voice that it taught and who kerned what.
    fn teach_voice(&self) {
        let Some(sheet) = self.ivars().voice_sheet.borrow().clone() else {
            return;
        };
        self.edit(
            |session| {
                let actor = session.actor().to_owned();
                match loveletter_font::kern_marks::teach_all_op(session.font(), &actor)? {
                    Some(op) => session.execute(op).map(|_| ()),
                    None => Ok(()),
                }
            },
            move |this, outcome| match outcome {
                Ok(()) => {
                    this.refresh();
                    this.show_rekern();
                    if let Some((voice, source)) = this.voice_now() {
                        sheet.show_voice(&voice, &source);
                    }
                    let (marks, can_teach) = this.voice_marks_now();
                    sheet.show_marks(&marks, can_teach);
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not teach the voice"), &e)),
            },
        );
    }

    /// Font > Kerning Voice…: the sheet.
    fn show_voice_sheet(&self) {
        if self.ivars().voice_sheet.borrow().is_some() {
            return;
        }
        let Some((voice, source)) = self.voice_now() else {
            self.set_status(tr!("Open or create a font first."));
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let (marks, can_teach) = self.voice_marks_now();
        let sheet = VoiceSheet::new(self.mtm(), self, &voice, &source, &marks, can_teach);
        // Set is offered once a number differs from what is shown. The
        // delegate receives what is typed in the fields, and the tick catches
        // a value set from outside the field editor.
        for field in sheet.number_fields() {
            // SAFETY: the delegate outlives the sheet and its fields; AppKit
            // keeps the delegate unretained, as it does the preview field's.
            unsafe { field.setDelegate(Some(ProtocolObject::from_ref(self))) };
        }
        begin_sheet(window, &sheet.window);
        *self.ivars().voice_sheet.borrow_mut() = Some(sheet);
    }

    /// Before a key or a click is handled, take in what another process
    /// (an agent, the CLI) wrote since the last tick. An edit is then built
    /// from the font as it is on disk, never from a copy half a second old,
    /// which would write an undone change of the agent's back.
    fn catch_up_before_input(&self) {
        let mask = objc2_app_kit::NSEventMask::KeyDown
            | objc2_app_kit::NSEventMask::LeftMouseDown
            | objc2_app_kit::NSEventMask::RightMouseDown;
        let this = self.retain();
        let monitor =
            block2::RcBlock::new(move |event: std::ptr::NonNull<objc2_app_kit::NSEvent>| {
                this.reload_now();
                event.as_ptr()
            });
        // SAFETY: the block returns the event it was given, as the monitor
        // requires. The monitor lives as long as the app, so the token it
        // returns is deliberately not kept for removal.
        let _ = unsafe {
            objc2_app_kit::NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &monitor)
        };
    }

    /// The Voice sheet offers Set only while a number differs from what it
    /// shows. Typing posts a notification. A value set from outside the
    /// field editor (accessibility, scripts) posts none, so the tick checks
    /// as well.
    fn follow_voice_fields(&self) {
        if let Some(sheet) = self.ivars().voice_sheet.borrow().as_ref() {
            sheet.follow_fields();
        }
    }

    fn close_voice_sheet(&self) {
        let Some(sheet) = self.ivars().voice_sheet.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Set or Reset: `kern voice set` / `kern voice reset`, as one undo step.
    /// Once the edit is in, `then` learns whether the voice was set.
    fn set_voice(
        &self,
        voice: Option<loveletter_font::Voice>,
        then: impl FnOnce(&Delegate, loveletter_font::Result<()>) + 'static,
    ) {
        if let Some(v) = &voice
            && let Err(e) = v.validate()
        {
            then(self, Err(e));
            return;
        }
        self.edit(
            move |session| session.execute(Op::SetVoice { voice }).map(|_| ()),
            move |this, outcome| {
                if outcome.is_ok() {
                    this.refresh();
                    this.show_rekern();
                }
                then(this, outcome);
            },
        );
    }

    fn apply_voice(&self) {
        let Some(sheet) = self.ivars().voice_sheet.borrow().clone() else {
            return;
        };
        // Nothing differs from what is shown, so there is nothing to set.
        // Opening the sheet and pressing Return never fixes a fitted voice in place.
        if !sheet.differs() {
            return;
        }
        let voice = match sheet.voice() {
            Ok(v) => v,
            Err(text) => {
                sheet.show_error(&text);
                return;
            }
        };
        self.set_voice(Some(voice), move |this, outcome| match outcome {
            Ok(()) => this.close_voice_sheet(),
            Err(e) => sheet.show_error(&plain_error(tr!("Could not set the voice"), &e)),
        });
    }

    fn reset_voice(&self) {
        let Some(sheet) = self.ivars().voice_sheet.borrow().clone() else {
            return;
        };
        self.set_voice(None, move |this, outcome| match outcome {
            Ok(()) => this.close_voice_sheet(),
            Err(e) => sheet.show_error(&plain_error(tr!("Could not set the voice"), &e)),
        });
    }

    /// Fit From Font…: `kern voice fit --like`, fitted off the main thread.
    /// It finds the voice that reproduces the reference's own kerning from
    /// its own shapes. The sheet reports that it is fitting, and Cancel calls
    /// the fit off. The tick sets the voice on the font.
    fn fit_voice(&self) {
        let Some(sheet) = self.ivars().voice_sheet.borrow().clone() else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setPrompt(Some(&NSString::from_str(tr!("Choose"))));
        panel.setMessage(Some(&NSString::from_str(tr!(
            "Choose a .ttf, .otf or .ttc file"
        ))));
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let Some(path) = panel.URL().and_then(|url| url.path()) else {
            return;
        };
        let path = PathBuf::from(path.to_string());
        let font = match self.ivars().session.borrow().as_ref() {
            Some(session) => session.font().clone(),
            None => {
                sheet.show_error(tr!("Open or create a font first."));
                return;
            }
        };
        *self.ivars().voice_task.borrow_mut() =
            Some(loveletter_font::BackgroundTask::start(move |_| {
                loveletter_compile::voice_like_file(&path, 0, &font)
            }));
        sheet.show_progress(tr!("Fitting the voice\u{2026}"));
        sheet.set_busy(true);
    }

    /// The tick: a fit that finished sets its voice on the font, as one undo
    /// step; for a fit that failed, the sheet shows why.
    fn poll_voice_fit(&self) {
        let polled = match self.ivars().voice_task.borrow().as_ref() {
            Some(task) => task.poll(),
            None => return,
        };
        let outcome = match polled {
            loveletter_font::Polled::Running => return,
            loveletter_font::Polled::Done(outcome) => Some(outcome),
            loveletter_font::Polled::Stopped => None,
        };
        self.ivars().voice_task.borrow_mut().take();
        let Some(sheet) = self.ivars().voice_sheet.borrow().clone() else {
            return;
        };
        sheet.set_busy(false);
        let Some(outcome) = outcome else {
            return;
        };
        let failed = |sheet: &VoiceSheet, e: &Error| {
            sheet.show_error(&plain_error(tr!("Could not fit the voice"), e));
        };
        let fit = match outcome {
            Ok(fit) => fit,
            Err(e) => {
                failed(&sheet, &e);
                return;
            }
        };
        let voice = fit.voice;
        self.set_voice(Some(voice), move |this, outcome| match outcome {
            Ok(()) => {
                if let Some((_, source)) = this.voice_now() {
                    sheet.show_voice(&voice, &source);
                }
                sheet.show_progress("");
            }
            Err(e) => failed(&sheet, &e),
        });
    }

    /// Cancel in the Voice sheet: call a running fit off and keep the sheet,
    /// or else close the sheet.
    fn cancel_voice(&self) {
        if let Some(task) = self.ivars().voice_task.borrow_mut().take() {
            task.cancel();
            if let Some(sheet) = self.ivars().voice_sheet.borrow().as_ref() {
                sheet.show_progress(tr!("Fit cancelled"));
                sheet.set_busy(false);
            }
            return;
        }
        self.close_voice_sheet();
    }

    /// After an edit: the pairs that it kerned again, on the last-change
    /// line. In a font whose table waits for Auto Kern, the line reports
    /// instead that the edit left the kerning as it was (`kerning_waits` in
    /// the CLI's reply).
    fn show_rekern(&self) {
        // An edit that was written off the main thread kerned in its own
        // session; the window's session kerned nothing for it.
        let (pairs, waited) = self.ivars().landed_rekern.get().unwrap_or_else(|| {
            self.ivars()
                .session
                .borrow()
                .as_ref()
                .map(|s| (s.last_rekern(), s.kerning_waited()))
                .unwrap_or((0, false))
        });
        self.show_rekerned(pairs, waited);
    }

    /// [`Self::show_rekern`] for an edit written in a session of its own:
    /// how many pairs it kerned again, and whether the kerning waited.
    fn show_rekerned(&self, pairs: usize, waited: bool) {
        let line = if pairs > 0 {
            ids::rekerned_line(pairs)
        } else if waited {
            ids::kerning_waited_line()
        } else {
            return;
        };
        let current = self
            .ivars()
            .last_change
            .get()
            .map(|l| l.stringValue().to_string())
            .unwrap_or_default();
        self.set_last_change(&if current.is_empty() {
            line
        } else {
            format!("{current}; {line}")
        });
    }

    /// Choose…: the platform's open panel fills the font field.
    fn choose_copy_path(&self) {
        let Some(sheet) = self.ivars().copy.borrow().clone() else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(true);
        panel.setPrompt(Some(&NSString::from_str(tr!("Choose"))));
        panel.setMessage(Some(&NSString::from_str(tr!(
            "Choose a .designspace, a .ufo, or a folder holding one"
        ))));
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            sheet.set_path(&PathBuf::from(path.to_string()));
        }
    }

    /// Copy: what `glyph copy <name> --from <font> --as <name>` does, as one
    /// undo step.
    fn apply_copy(&self) {
        let Some(sheet) = self.ivars().copy.borrow().clone() else {
            return;
        };
        let from = sheet.path();
        if from.as_os_str().is_empty() {
            sheet.show_error(tr!("Choose the font to copy from."));
            return;
        }
        let name = sheet.glyph.stringValue().to_string().trim().to_owned();
        if name.is_empty() {
            sheet.show_error(tr!("Name the glyph to copy."));
            return;
        }
        let as_name = sheet.as_name.stringValue().to_string().trim().to_owned();
        let as_name = (!as_name.is_empty()).then_some(as_name);
        let label = from.display().to_string();
        let copied = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_format::open_font_to_borrow_from(&from).and_then(|source| {
                loveletter_font::glyph_copy::copy_glyph(
                    session.font(),
                    &source,
                    &label,
                    &name,
                    as_name.as_deref(),
                )
            })
        };
        let copied = match copied {
            Ok(copied) => copied,
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not copy the glyph"), &e));
                return;
            }
        };
        let op = copied.op.clone();
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_copy_sheet();
                    this.refresh();
                    this.set_status(&ids::copied_with_parts_line(
                        &copied.glyph,
                        &label,
                        &copied.brought_along,
                    ));
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not copy the glyph"), &e)),
            },
        );
    }

    /// The family's designspace and style names (the first style first),
    /// and the style shown now; `None` when no font is open.
    fn family_now(&self) -> Option<(std::path::PathBuf, Vec<String>, String)> {
        let guard = self.ivars().session.borrow();
        let session = guard.as_ref()?;
        let path = session.store().designspace_path()?.to_path_buf();
        let styles = loveletter_format::UfoStore::family_styles(&path)
            .map(|s| s.into_iter().map(|s| s.name).collect())
            .unwrap_or_default();
        Some((path, styles, session.style().to_owned()))
    }

    /// Open the style `name` of the family at `path` in place of the one
    /// shown, keeping the edit scope; the switcher updates to match.
    fn open_style(
        &self,
        path: &std::path::Path,
        name: Option<&str>,
    ) -> loveletter_font::Result<()> {
        let only = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .is_some_and(|s| s.only());
        let mut session = FamilySession::open(path, name, ACTOR)?;
        session.set_only(only);
        self.install_session(session);
        self.refresh();
        self.rebuild_style_popup();
        Ok(())
    }

    /// Font > Add Style…: the sheet, starting from the style shown.
    fn show_add_style_sheet(&self) {
        if self.ivars().add_style.borrow().is_some() {
            return;
        }
        let Some((_, styles, current)) = self.family_now() else {
            self.set_status(tr!("Open or create a font to add a style to it."));
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::add_style::AddStyleSheet::new(self.mtm(), self, &styles, &current);
        begin_sheet(window, &sheet.window);
        *self.ivars().add_style.borrow_mut() = Some(sheet);
    }

    fn close_add_style_sheet(&self) {
        let Some(sheet) = self.ivars().add_style.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Add the style as `font add-style` does, off the main thread. The
    /// style is drawn at its weight unless the check box says to keep it. The
    /// sheet reports what it is doing, Add waits, and Cancel calls the work
    /// off. The tick shows the new style when it is written.
    fn apply_add_style(&self) {
        let Some(sheet) = self.ivars().add_style.borrow().clone() else {
            return;
        };
        let Some((path, _, _)) = self.family_now() else {
            return;
        };
        if self.ivars().add_style_task.borrow().is_some() {
            return;
        }
        let name = sheet.name.stringValue().to_string().trim().to_owned();
        let place = sheet.location.stringValue().to_string();
        let location = if place.trim().is_empty() {
            Ok(loveletter_format::suggested_style_location(&name))
        } else {
            loveletter_format::parse_style_location(&place)
        };
        let location = match location {
            Ok(location) => location,
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not add the style"), &e));
                return;
            }
        };
        let weight = sheet.weight();
        let start = sheet.start_style();
        let family = path.clone();
        let progress = match weight {
            loveletter_format::StyleWeight::Keep => trf!("Adding the style {}\u{2026}", name),
            _ => trf!("Drawing the style {} at its weight\u{2026}", name),
        };
        let task = loveletter_font::BackgroundTask::start(move |cancelled| {
            loveletter_format::add_style_at_weight(
                &family,
                &name,
                &location,
                start.as_deref(),
                weight,
                ACTOR,
                cancelled,
            )
        });
        *self.ivars().add_style_task.borrow_mut() = Some((path, task));
        sheet.show_progress(&progress);
        sheet.set_busy(true);
    }

    /// The tick: a style that was added is shown; for one that could not be
    /// added, the sheet shows why.
    fn poll_add_style(&self) {
        let polled = match self.ivars().add_style_task.borrow().as_ref() {
            Some((_, task)) => task.poll(),
            None => return,
        };
        let outcome = match polled {
            loveletter_font::Polled::Running => return,
            loveletter_font::Polled::Done(outcome) => outcome,
            loveletter_font::Polled::Stopped => Ok(None),
        };
        let Some((path, _)) = self.ivars().add_style_task.borrow_mut().take() else {
            return;
        };
        let sheet = self.ivars().add_style.borrow().clone();
        if let Some(sheet) = &sheet {
            sheet.set_busy(false);
        }
        match outcome {
            Ok(Some(added)) => {
                self.close_add_style_sheet();
                let style = added.added;
                match self.open_style(&path, Some(&style.name)) {
                    Ok(()) => self.set_last_change(&match added.weight {
                        Some(w) => trf!("Added the style {}, drawn at weight {}", style.name, w.to),
                        None => trf!("Added the style {}", style.name),
                    }),
                    Err(e) => self.set_status(&plain_error(tr!("Could not open the style"), &e)),
                }
            }
            Ok(None) => {
                if let Some(sheet) = &sheet {
                    sheet.show_progress(tr!("Adding the style was cancelled"));
                }
            }
            Err(e) => {
                if let Some(sheet) = &sheet {
                    sheet.show_error(&plain_error(tr!("Could not add the style"), &e));
                }
            }
        }
    }

    /// Cancel in the Add Style sheet: call a running add off and keep the
    /// sheet (what it wrote is taken out again), or else close the sheet.
    fn cancel_add_style(&self) {
        if let Some((_, task)) = self.ivars().add_style_task.borrow_mut().take() {
            task.cancel();
            if let Some(sheet) = self.ivars().add_style.borrow().as_ref() {
                sheet.show_progress(tr!("Adding the style was cancelled"));
                sheet.set_busy(false);
            }
            return;
        }
        self.close_add_style_sheet();
    }

    /// Font > Remove Style…: ask, then take the shown style out of the family
    /// as `font remove-style` does. This is one change in the family's
    /// history, which the first style shows, so Edit > Undo puts it back.
    fn ask_remove_style(&self) {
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
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let this = self.retain();
        crate::alert::show(
            self.mtm(),
            window,
            &crate::alert::Alert {
                id: ids::REMOVE_STYLE_ALERT,
                title: &trf!("Remove the style {} from the family?", current),
                detail: tr!(
                    "Its files wait in the family's history folder; Edit > Undo puts the style back."
                ),
                buttons: &[
                    crate::alert::Button {
                        caption: tr!("Remove"),
                        id: ids::REMOVE_STYLE_CONFIRM,
                    },
                    crate::alert::Button {
                        caption: tr!("Cancel"),
                        id: ids::REMOVE_STYLE_CANCEL,
                    },
                ],
                critical: true,
            },
            move |answer| {
                if answer == 0 {
                    this.remove_style(&path, &current);
                }
            },
        );
    }

    fn remove_style(&self, path: &std::path::Path, name: &str) {
        match loveletter_format::UfoStore::remove_style(path, name, ACTOR) {
            Ok(_) => match self.open_style(path, None) {
                Ok(()) => self.set_last_change(&trf!("Removed the style {}", name)),
                Err(e) => self.set_status(&plain_error(tr!("Could not open the style"), &e)),
            },
            Err(e) => self.set_status(&plain_error(tr!("Could not remove the style"), &e)),
        }
    }

    /// Font › Names and Licence…: the sheet, filled from the font.
    fn show_rename_sheet(&self) {
        if self.ivars().rename.borrow().is_some() {
            return;
        }
        let shown = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font to set its names and licence."));
                return;
            };
            session.font().info.clone()
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = RenameSheet::new(self.mtm(), self, &shown);
        begin_sheet(window, &sheet.window);
        *self.ivars().rename.borrow_mut() = Some(sheet);
    }

    fn close_rename_sheet(&self) {
        let Some(sheet) = self.ivars().rename.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    fn apply_rename(&self) {
        let Some(sheet) = self.ivars().rename.borrow().clone() else {
            return;
        };
        if sheet.family.stringValue().to_string().trim().is_empty() {
            sheet.show_error(tr!("A font needs a family name."));
            return;
        }
        let Some(current) = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .map(|s| s.font().info.clone())
        else {
            return;
        };
        // A version or a link that cannot be stored is refused here, with
        // the reason and the next step in the sheet.
        let info = match sheet.edit().applied_to(&current) {
            Ok(info) => info,
            Err(e) => {
                sheet.show_error(&plain_error(
                    tr!("Could not change the names and licence"),
                    &e,
                ));
                return;
            }
        };
        let style = info.style_name.clone();
        // "Rename the style's files too" is `font set-info --files`: in a
        // family, the style is renamed everywhere that it is named.
        let files = sheet.files.state() == objc2_app_kit::NSControlStateValueOn;
        let family_rename = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .filter(|_| files)
            .and_then(|s| {
                s.store()
                    .style_rename_target(&current.style_name, &style)
                    .map(|ds| (ds, s.actor().to_owned()))
            });
        if let Some((ds, actor)) = family_rename {
            let renamed_from = current.style_name.clone();
            let renamed_to = style.clone();
            // What the sheet set besides the style's name is one change. The
            // files then move, and the window opens the style under its new
            // name.
            let before_rename = FontInfo {
                style_name: current.style_name.clone(),
                ..info
            };
            self.edit(
                move |session| {
                    if before_rename != current {
                        session.execute(Op::SetInfo {
                            info: before_rename,
                        })?;
                    }
                    loveletter_format::UfoStore::rename_style(
                        &ds,
                        &current.style_name,
                        &style,
                        &actor,
                    )?;
                    Ok(ds)
                },
                move |this, outcome| match outcome
                    .and_then(|ds| this.open_style(&ds, Some(renamed_to.trim())))
                {
                    Ok(()) => {
                        this.close_rename_sheet();
                        this.set_last_change(&trf!(
                            "Renamed the style {} to {}",
                            renamed_from,
                            renamed_to.trim()
                        ));
                    }
                    Err(e) => {
                        sheet.show_error(&plain_error(tr!("Could not rename the font"), &e));
                    }
                },
            );
            return;
        }
        if info == current {
            self.close_rename_sheet();
            return;
        }
        self.edit(
            move |session| session.execute(Op::SetInfo { info }),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_rename_sheet();
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(
                    tr!("Could not change the names and licence"),
                    &e,
                )),
            },
        );
    }

    /// Font > Monospace…: one width for every glyph, or proportional again.
    fn show_monospace_sheet(&self) {
        if self.ivars().monospace.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to set its width."));
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = MonospaceSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().monospace.borrow_mut() = Some(sheet);
    }

    fn close_monospace_sheet(&self) {
        let Some(sheet) = self.ivars().monospace.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    fn apply_monospace(&self) {
        let Some(sheet) = self.ivars().monospace.borrow().clone() else {
            return;
        };
        let text = sheet.width.stringValue().to_string();
        let Ok(width) = text.trim().parse::<f64>() else {
            sheet.show_error(tr!("Write the shared width as a number, like 600."));
            return;
        };
        self.monospace_op(
            Op::SetMonospace {
                advance: Some(width),
            },
            &sheet,
        );
    }

    fn make_proportional(&self) {
        let Some(sheet) = self.ivars().monospace.borrow().clone() else {
            return;
        };
        self.monospace_op(Op::SetMonospace { advance: None }, &sheet);
    }

    /// Run `font set-monospace` from the sheet; a refusal stays in it.
    fn monospace_op(&self, op: Op, sheet: &MonospaceSheet) {
        let sheet = sheet.clone();
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_monospace_sheet();
                    this.refresh();
                    this.show_rekern();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not set the width"), &e)),
            },
        );
    }

    /// Font > Overshoot and Ink Traps…: the style's overshoot for each zone,
    /// and its ink traps, filled from the font as it is.
    fn show_overshoot_sheet(&self) {
        if self.ivars().overshoot.borrow().is_some() {
            return;
        }
        let rules = {
            let guard = self.ivars().session.borrow();
            match guard.as_ref() {
                Some(session) => session.font().style.rules.clone(),
                None => {
                    self.set_status(tr!("Open or create a font to set its overshoot."));
                    return;
                }
            }
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = OvershootSheet::new(self.mtm(), self, &rules);
        begin_sheet(window, &sheet.window);
        *self.ivars().overshoot.borrow_mut() = Some(sheet);
    }

    fn close_overshoot_sheet(&self) {
        let Some(sheet) = self.ivars().overshoot.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Apply the sheet as one `font set-style`, which keeps the pen and every
    /// other rule; a refusal stays in the sheet.
    fn apply_overshoot(&self) {
        let Some(sheet) = self.ivars().overshoot.borrow().clone() else {
            return;
        };
        let mut style = match self.ivars().session.borrow().as_ref() {
            Some(session) => session.font().style.clone(),
            None => return,
        };
        match sheet.rules(&style.rules) {
            Ok(rules) => style.rules = rules,
            Err(text) => {
                sheet.show_error(&text);
                return;
            }
        }
        self.edit(
            move |session| session.execute(Op::SetStyle { style }),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_overshoot_sheet();
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not set the overshoot"), &e)),
            },
        );
    }

    /// Font > Add Glyphs from Template…: every template, with how many
    /// glyphs each would add.
    fn show_add_template_sheet(&self) {
        if self.ivars().add_template.borrow().is_some() {
            return;
        }
        let counts = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                drop(guard);
                self.set_status(tr!("Open or create a font to add glyphs to it."));
                return;
            };
            loveletter_font::template::missing_counts(session.font())
        };
        let counts = match counts {
            Ok(counts) => counts,
            Err(e) => {
                self.set_status(&plain_error(tr!("Could not add the glyphs"), &e));
                return;
            }
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let choices = counts
            .into_iter()
            .map(|(name, script, missing)| TemplateChoice {
                name,
                script,
                missing,
            })
            .collect();
        let sheet = AddTemplateSheet::new(self.mtm(), self, choices);
        begin_sheet(window, &sheet.window);
        *self.ivars().add_template.borrow_mut() = Some(sheet);
    }

    fn close_add_template_sheet(&self) {
        let Some(sheet) = self.ivars().add_template.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Run `font add-template` for the chosen template, in one undo step.
    /// The grid scrolls to the first glyph added, and the last-change line
    /// reports how many were added. A refusal stays in the sheet.
    fn apply_add_template(&self) {
        let Some(sheet) = self.ivars().add_template.borrow().clone() else {
            return;
        };
        let Some(choice) = sheet.chosen().cloned() else {
            return;
        };
        let addition = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::template::addition(session.font(), &choice.name)
        };
        let addition = match addition {
            Ok(addition) => addition,
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not add the glyphs"), &e));
                return;
            }
        };
        let skipped: Vec<char> = addition.skipped.iter().map(|s| s.character).collect();
        let added = addition.added;
        let op = addition.op;
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_add_template_sheet();
                    this.set_last_change(&ids::add_template_line(
                        added.len(),
                        &choice.script,
                        &skipped,
                    ));
                    this.refresh();
                    this.show_rekern();
                    if let Some(first) = added.first() {
                        this.reveal_group_in_grid(first);
                    }
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not add the glyphs"), &e)),
            },
        );
    }

    /// Font › More Commands…: the command sheet, for the commands that have
    /// no control of their own. It lists them from `loveletter schema`, which
    /// is read once for each build of the command.
    fn show_command_sheet(&self) {
        if self.ivars().command_sheet.borrow().is_some() {
            return;
        }
        let names: Vec<String> = match self.ivars().session.borrow().as_ref() {
            Some(session) => session.font().glyphs.keys().cloned().collect(),
            None => {
                self.set_status(tr!("Open or create a font first."));
                return;
            }
        };
        let schema = match loveletter_format::command_schema() {
            Ok(schema) => schema,
            Err(e) => {
                self.set_status(&plain_error(tr!("Could not read the commands"), &e));
                return;
            }
        };
        let forms = ids::command_sheet::served_forms(&schema);
        let glyph = self
            .ivars()
            .editor_field
            .get()
            .map(|f| f.stringValue().to_string().trim().to_owned())
            .unwrap_or_default();
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::command_sheet::CommandSheet::new(
            self.mtm(),
            self,
            ProtocolObject::from_ref(self),
            forms,
            glyph,
            &names,
        );
        begin_sheet(window, &sheet.window);
        *self.ivars().command_sheet.borrow_mut() = Some(std::rc::Rc::new(sheet));
    }

    /// Run or Preview in the command sheet.
    fn run_command_sheet(&self, preview: bool) {
        let sheet = self.ivars().command_sheet.borrow().clone();
        let place = self.ivars().session.borrow().as_ref().map(|s| s.place());
        if let (Some(sheet), Some(place)) = (sheet, place) {
            sheet.start(place, preview);
        }
    }

    /// Close (Esc, ⌘.) in the command sheet; while a command runs, Cancel,
    /// which stops it and keeps the sheet up.
    fn close_command_sheet(&self) {
        let Some(sheet) = self.ivars().command_sheet.borrow().clone() else {
            return;
        };
        if sheet.is_running() {
            sheet.stop();
            return;
        }
        self.ivars().command_sheet.borrow_mut().take();
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// The tick's work for the command sheet. Once a command that changed
    /// the font has ended, the window takes the change in at once, and Edit
    /// › Undo names it.
    fn poll_command_sheet(&self) {
        let sheet = self.ivars().command_sheet.borrow().clone();
        // A value can change without a keystroke (VoiceOver or an agent
        // sets it), so each tick also brings the greyed fields up to date.
        if let Some(sheet) = &sheet {
            sheet.follow_fields();
        }
        if let Some(sheet) = sheet
            && sheet.poll(self.mtm()) == Some(true)
        {
            self.reload_now();
            self.update_history_items();
        }
    }

    /// Glyph > Advance…: the sheet, filled with the current glyph's advance.
    fn show_advance_sheet(&self) {
        if self.ivars().advance.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let current = {
            let guard = self.ivars().session.borrow();
            guard
                .as_ref()
                .and_then(|s| s.font().glyph(&name).ok())
                .map(|g| g.advance)
                .unwrap_or(500.0)
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = AdvanceSheet::new(self.mtm(), self, current);
        begin_sheet(window, &sheet.window);
        *self.ivars().advance.borrow_mut() = Some(sheet);
    }

    fn close_advance_sheet(&self) {
        let Some(sheet) = self.ivars().advance.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    fn apply_advance(&self) {
        let Some(sheet) = self.ivars().advance.borrow().clone() else {
            return;
        };
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let text = sheet.width.stringValue().to_string();
        let Ok(advance) = text.trim().parse::<f64>() else {
            sheet.show_error(tr!("Write the advance as a number, like 600."));
            return;
        };
        let watch = self.watch_relatives(&name);
        self.glyph_sheet_op(
            Op::SetAdvance {
                glyph: name,
                advance,
            },
            tr!("Could not set the advance"),
            &sheet,
            move |this| {
                this.close_advance_sheet();
                this.add_relatives_left_behind(watch.as_ref());
            },
        );
    }

    /// Glyph > Aperture…: the sheet, with the current glyph named and its
    /// opening as it is now.
    fn show_aperture_sheet(&self) {
        if self.ivars().aperture.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let now = {
            let guard = self.ivars().session.borrow();
            guard
                .as_ref()
                .and_then(|s| {
                    let font = s.font();
                    let glyph = font.glyph(&name).ok()?;
                    loveletter_font::measure_glyph(font, glyph).ok()
                })
                .and_then(|m| m.aperture)
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = ApertureSheet::new(self.mtm(), self, &name, &ids::aperture_now(now));
        begin_sheet(window, &sheet.window);
        *self.ivars().aperture.borrow_mut() = Some(sheet);
    }

    fn close_aperture_sheet(&self) {
        let Some(sheet) = self.ivars().aperture.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// The same work that `glyph aperture` does: every glyph named, in one
    /// undo step, and the last-change line reports where each opening went.
    fn apply_aperture(&self) {
        let Some(sheet) = self.ivars().aperture.borrow().clone() else {
            return;
        };
        let glyphs: Vec<String> = sheet
            .glyphs
            .stringValue()
            .to_string()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        if glyphs.is_empty() {
            sheet.show_error(tr!("Name at least one glyph."));
            return;
        }
        let Ok(by) = sheet.by.stringValue().to_string().trim().parse::<f64>() else {
            sheet.show_error(tr!(
                "Write the change as a number of x-heights, like -0.05."
            ));
            return;
        };
        let failed = tr!("Could not change the aperture");
        let worked = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::aperture_op(session.font(), &glyphs, by)
        };
        let (op, changes, skipped) = match worked {
            Ok(worked) => worked,
            Err(e) => {
                sheet.show_error(&plain_error(failed, &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_aperture_sheet();
                    let changes: Vec<(&str, f64, f64, f64)> = changes
                        .iter()
                        .map(|c| (c.glyph.as_str(), c.before, c.after, c.asked))
                        .collect();
                    let skipped: Vec<&str> = skipped.iter().map(|s| s.glyph.as_str()).collect();
                    this.set_last_change(&ids::aperture_line(&changes, &skipped));
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(failed, &e)),
            },
        );
    }

    /// Font > Marks…: the sheet over the font's marks, opened on the first
    /// mark (or on a new one when there are none).
    /// Font > Kerning Groups…: the groups that `group list` lists, with
    /// the first one shown.
    fn show_groups_sheet(&self) {
        if self.ivars().groups.borrow().is_some() {
            return;
        }
        self.reload_now();
        let groups: Vec<String> = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            session.font().groups.keys().cloned().collect()
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::groups::GroupsSheet::new(self.mtm(), self, &groups);
        begin_sheet(window, &sheet.window);
        if !groups.is_empty() {
            sheet.select_group(1);
        }
        *self.ivars().groups.borrow_mut() = Some(sheet);
        self.show_chosen_group();
    }

    /// Fill the Kerning Groups sheet with the group that its popup names.
    fn show_chosen_group(&self) {
        let Some(sheet) = self.ivars().groups.borrow().clone() else {
            return;
        };
        let guard = self.ivars().session.borrow();
        let Some(session) = guard.as_ref() else {
            return;
        };
        match sheet
            .chosen_group()
            .and_then(|name| session.font().groups.get(&name).map(|m| (name, m.clone())))
        {
            Some((name, members)) => sheet.fill(&name, &members),
            None => sheet.fill("", &[]),
        }
    }

    fn close_groups_sheet(&self) {
        let Some(sheet) = self.ivars().groups.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Font > Reference Fonts…: the installed references, as `kern reference
    /// show` reads them. The reading runs off the main thread.
    fn show_references_sheet(&self) {
        if self.ivars().references.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to see its reference fonts."));
            return;
        }
        let sheet = crate::references::ReferencesSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().references.borrow_mut() = Some(sheet);
        self.read_references();
    }

    /// Read the references again (after a mark, which changes who votes).
    /// The readings are kept, so only a first reading takes long.
    fn read_references(&self) {
        let job = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let font = session.font().clone();
            let root = session.store().root().to_path_buf();
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            *self.ivars().references_stop.borrow_mut() = stop.clone();
            move || loveletter_compile::kern_reference::installed_references(&font, &root, &stop)
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        *self.ivars().references_pending.borrow_mut() = Some(rx);
        if let Some(sheet) = self.ivars().references.borrow().as_ref() {
            sheet.set_reading(true);
        }
    }

    /// The tick's work for the reference reading: show it when it is in.
    fn poll_references(&self) {
        let result = match self.ivars().references_pending.borrow().as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(Error::new(
                    loveletter_font::ErrorCode::Internal,
                    tr!("the reading of the reference fonts stopped without a result"),
                ))),
            },
            None => None,
        };
        let Some(read) = result else {
            return;
        };
        *self.ivars().references_pending.borrow_mut() = None;
        let Some(sheet) = self.ivars().references.borrow().clone() else {
            return;
        };
        sheet.set_reading(false);
        match read {
            Ok(set) => {
                let guard = self.ivars().session.borrow();
                let Some(session) = guard.as_ref() else {
                    return;
                };
                let font = session.font();
                let rows = set
                    .references
                    .iter()
                    .map(|r| {
                        ids::ReferenceRow::new(
                            font,
                            &r.file,
                            &r.family,
                            &r.style,
                            r.votes,
                            r.excluded.as_deref(),
                        )
                    })
                    .collect();
                let marks = ids::reference_marks_line(font);
                let summary = ids::references_summary(set.voting, set.references.len());
                drop(guard);
                *self.ivars().references_voice.borrow_mut() = set.voice;
                self.ivars().references_voting.set(set.voting);
                sheet.show(
                    self.mtm(),
                    self,
                    rows,
                    &summary,
                    &marks,
                    set.voice.is_some(),
                );
            }
            Err(e) => sheet.show_error(&plain_error(tr!("Could not read the reference fonts"), &e)),
        }
    }

    fn references_choose(&self, index: usize) {
        let Some(sheet) = self.ivars().references.borrow().clone() else {
            return;
        };
        if sheet.choose(index).is_some() {
            sheet.show_error("");
            sheet.draw_list(self.mtm(), self);
        }
    }

    /// Mark Good, Mark Bad or Clear Mark: the op that `kern reference mark`
    /// makes on the chosen reference, in one undo step.
    fn mark_reference(&self, verdict: Option<loveletter_font::kern_reference::ReferenceVerdict>) {
        let Some(sheet) = self.ivars().references.borrow().clone() else {
            return;
        };
        let Some(row) = sheet.chosen() else {
            sheet.show_error(tr!("Choose a reference in the list to mark it."));
            return;
        };
        let file = row.file;
        let content = loveletter_compile::kern_reference::content_of(std::path::Path::new(&file));
        self.edit(
            move |session| {
                let op = loveletter_font::kern_reference::mark_op(
                    session.font(),
                    &file,
                    verdict,
                    "",
                    session.actor(),
                    content.as_deref(),
                )?;
                session.execute(op)
            },
            move |this, outcome| match outcome {
                Ok(_) => {
                    sheet.show_error("");
                    this.refresh();
                    this.read_references();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not mark the reference"), &e)),
            },
        );
    }

    /// Use Their Voice: keep the median voice of the references that vote,
    /// as `kern reference show --set` does.
    fn use_reference_voice(&self) {
        let Some(sheet) = self.ivars().references.borrow().clone() else {
            return;
        };
        let Some(voice) = *self.ivars().references_voice.borrow() else {
            sheet.show_error(tr!(
                "No reference votes, so there is no voice to use. Mark one good to let it vote."
            ));
            return;
        };
        let voting = self.ivars().references_voting.get();
        self.set_voice(Some(voice), move |this, outcome| match outcome {
            Ok(()) => {
                this.close_references_sheet();
                this.set_last_change(&ids::references_voice_line(voting));
            }
            Err(e) => sheet.show_error(&plain_error(tr!("Could not set the voice"), &e)),
        });
    }

    fn close_references_sheet(&self) {
        let Some(sheet) = self.ivars().references.borrow_mut().take() else {
            return;
        };
        // A closed sheet's reading is nobody's: it stops, and its result
        // is not waited for.
        self.ivars()
            .references_stop
            .borrow()
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.ivars().references_pending.borrow_mut().take();
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Font > Kerning Pairs…: every pair, as `kern list` lists them.
    fn show_pairs_sheet(&self) {
        if self.ivars().pairs.borrow().is_some() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to kern it."));
            return;
        }
        let sheet = crate::kerning_pairs::PairsSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().pairs.borrow_mut() = Some(sheet);
        self.refresh_pairs_sheet();
    }

    /// Draw the list again when the search or a switch moved.
    fn follow_pairs_sheet(&self) {
        let Some(sheet) = self.ivars().pairs.borrow().clone() else {
            return;
        };
        if let Some(session) = self.ivars().session.borrow().as_ref() {
            sheet.follow(self.mtm(), self, session.font());
        }
    }

    /// Draw the list again from the font as it stands now.
    fn refresh_pairs_sheet(&self) {
        let Some(sheet) = self.ivars().pairs.borrow().clone() else {
            return;
        };
        if let Some(session) = self.ivars().session.borrow().as_ref() {
            sheet.draw(self.mtm(), self, session.font());
        }
    }

    fn pairs_choose(&self, index: usize) {
        let Some(sheet) = self.ivars().pairs.borrow().clone() else {
            return;
        };
        if let Some(session) = self.ivars().session.borrow().as_ref() {
            sheet.choose(self.mtm(), self, session.font(), index);
        }
    }

    /// Mark Good or Clear Mark: the op that `kern mark` makes on the chosen
    /// pair, in one undo step. The list follows through the refresh.
    fn mark_pair(&self, verdict: loveletter_font::kern_marks::KernVerdict) {
        let Some(sheet) = self.ivars().pairs.borrow().clone() else {
            return;
        };
        let Some(pair) = sheet.chosen() else {
            sheet.show_error(tr!("Choose a pair in the list to mark it."));
            return;
        };
        self.edit(
            move |session| {
                let op = loveletter_font::kern_marks::mark_op(
                    session.font(),
                    &pair.first,
                    &pair.second,
                    verdict,
                    session.actor(),
                )?;
                match op {
                    Some(op) => session.execute(op).map(|_| ()),
                    None => Ok(()),
                }
            },
            move |this, outcome| match outcome {
                Ok(()) => {
                    sheet.show_error("");
                    this.refresh();
                    this.show_rekern();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not mark the pair"), &e)),
            },
        );
    }

    fn close_pairs_sheet(&self) {
        let Some(sheet) = self.ivars().pairs.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Set: the op that `group set` makes, in one undo step.
    fn set_group(&self) {
        let Some(sheet) = self.ivars().groups.borrow().clone() else {
            return;
        };
        let (name, members) = match sheet.read() {
            Ok(read) => read,
            Err(text) => {
                sheet.show_error(&text);
                return;
            }
        };
        let line = ids::group_set_line(&name, &members);
        self.edit(
            move |session| session.execute(Op::SetGroup { name, members }),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_groups_sheet();
                    this.set_last_change(&line);
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not set the group"), &e)),
            },
        );
    }

    fn show_marks_sheet(&self) {
        if self.ivars().marks.borrow().is_some() {
            return;
        }
        // Open on the font as it is on disk, so that an agent's change from a
        // moment ago, before the tick took it in, appears in the sheet at once.
        self.reload_now();
        let marks: Vec<String> = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            loveletter_font::shapes::mark_list(session.font())
                .into_iter()
                .map(|m| m.name)
                .collect()
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::marks::MarksSheet::new(self.mtm(), self, &marks);
        begin_sheet(window, &sheet.window);
        *self.ivars().marks.borrow_mut() = Some(sheet);
        if !marks.is_empty() {
            if let Some(sheet) = self.ivars().marks.borrow().as_ref() {
                sheet.select_mark(1);
            }
            self.show_chosen_mark();
        }
    }

    /// Fill the Marks sheet with the mark that its popup names.
    fn show_chosen_mark(&self) {
        let Some(sheet) = self.ivars().marks.borrow().clone() else {
            return;
        };
        let guard = self.ivars().session.borrow();
        let Some(session) = guard.as_ref() else {
            return;
        };
        match sheet.chosen_mark().and_then(|name| {
            loveletter_font::shapes::mark_list(session.font())
                .into_iter()
                .find(|m| m.name == name)
        }) {
            Some(mark) => sheet.fill(&mark.name, mark.shapes.first(), &mark.placed_in),
            None => sheet.fill("", None, &[]),
        }
    }

    fn close_marks_sheet(&self) {
        let Some(sheet) = self.ivars().marks.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Delete Mark: the op that `font mark delete` makes, for the mark that
    /// the popup names, which no glyph places.
    fn delete_mark(&self) {
        let Some(sheet) = self.ivars().marks.borrow().clone() else {
            return;
        };
        let Some(name) = sheet.chosen_mark() else {
            return;
        };
        let failed = tr!("Could not delete the mark");
        let op = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::shapes::mark_delete_op(session.font(), &name)
        };
        let op = match op {
            Ok(op) => op,
            Err(e) => {
                sheet.show_error(&plain_error(failed, &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.close_marks_sheet();
                    this.set_last_change(&ids::mark_deleted_line(&name));
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(failed, &e)),
            },
        );
    }

    /// The same op that `font mark set` makes. The mark's first shape comes
    /// from the sheet and its other shapes are kept. Every glyph that places
    /// the mark is redrawn, in one undo step.
    fn apply_mark(&self) {
        let Some(sheet) = self.ivars().marks.borrow().clone() else {
            return;
        };
        let (name, kind, values) = match sheet.read() {
            Ok(read) => read,
            Err(text) => {
                sheet.show_error(&text);
                return;
            }
        };
        let failed = tr!("Could not set the mark");
        let op = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let existing = loveletter_font::shapes::mark_list(session.font())
                .into_iter()
                .find(|m| m.name == name)
                .map(|m| m.shapes)
                .unwrap_or_default();
            loveletter_font::Shape::with_params(kind, values, existing.first()).and_then(|first| {
                let mut shapes = existing.clone();
                match shapes.first_mut() {
                    Some(s) => *s = first,
                    None => shapes.push(first),
                }
                loveletter_font::shapes::mark_set_op(session.font(), &name, shapes)
            })
        };
        let op = match op {
            Ok(op) => op,
            Err(e) => {
                sheet.show_error(&plain_error(failed, &e));
                return;
            }
        };
        let mark_glyph = loveletter_font::mark_glyph_name(&name);
        self.edit(
            move |session| {
                session.execute(op)?;
                Ok(loveletter_font::shapes::placed_in(
                    session.font(),
                    &mark_glyph,
                ))
            },
            move |this, outcome| match outcome {
                Ok(placed_in) => {
                    this.close_marks_sheet();
                    this.set_last_change(&ids::mark_set_line(&name, &placed_in));
                    this.refresh();
                }
                Err(e) => sheet.show_error(&plain_error(failed, &e)),
            },
        );
    }

    /// Glyph > Parts in Glyph…: the sheet over the field's glyph.
    fn show_parts_sheet(&self) {
        if self.ivars().parts.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::parts::PartsSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        // A look-alike is offered the letter that it is drawn like.
        if let Some(session) = self.ivars().session.borrow().as_ref()
            && let Some(source) = session
                .font()
                .glyph(&name)
                .ok()
                .and_then(|g| loveletter_font::look_alikes::source_glyph(session.font(), g))
        {
            sheet.suggest_source(&source.name);
        }
        *self.ivars().parts.borrow_mut() = Some((sheet, name));
        self.fill_parts();
    }

    /// Show the glyph's parts and the glyphs that it could be built from.
    fn fill_parts(&self) {
        let Some((sheet, glyph)) = self.ivars().parts.borrow().clone() else {
            return;
        };
        let guard = self.ivars().session.borrow();
        let Some(session) = guard.as_ref() else {
            return;
        };
        sheet.fill(&crate::parts::parts(session.font(), &glyph));
    }

    fn close_parts_sheet(&self) {
        let Some((sheet, _)) = self.ivars().parts.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Add, link, remove or detach: the ops that `glyph add-part`, `glyph
    /// link`, `glyph remove-part` and `glyph detach --part` make, one undo
    /// step each. The sheet stays up, with the list brought up to date.
    fn change_parts(&self, action: ids::PartAction) {
        let Some((sheet, glyph)) = self.ivars().parts.borrow().clone() else {
            return;
        };
        let failed = tr!("Could not change the parts");
        let op = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let font = session.font();
            match action {
                ids::PartAction::Added | ids::PartAction::Linked => {
                    let Some(source) = sheet.chosen_source() else {
                        sheet.show_error(tr!("Name a glyph to add or link to."));
                        return;
                    };
                    if action == ids::PartAction::Added {
                        let (at, scale, rotate) = match sheet.read() {
                            Ok(read) => read,
                            Err(text) => {
                                sheet.show_error(&text);
                                return;
                            }
                        };
                        loveletter_font::parts::add_part_op(
                            font, &glyph, &source, at, scale, rotate,
                        )
                        .map(|op| (op, source))
                    } else {
                        loveletter_font::parts::link_op(font, &glyph, &source)
                            .map(|(op, _)| (op, source))
                    }
                }
                ids::PartAction::Removed | ids::PartAction::Detached => {
                    let Some(part) = sheet.chosen_part() else {
                        sheet.show_error(tr!("Choose a part first."));
                        return;
                    };
                    if action == ids::PartAction::Removed {
                        loveletter_font::parts::remove_part_op(font, &glyph, &part.base)
                    } else {
                        loveletter_font::parts::detach_op(font, &glyph, Some(&part.base))
                    }
                    .map(|op| (op, part.base))
                }
            }
        };
        let (op, part) = match op {
            Ok(op) => op,
            Err(e) => {
                sheet.show_error(&plain_error(failed, &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    sheet.show_error("");
                    this.set_last_change(&ids::part_line(action, &part, &glyph));
                    this.refresh();
                    this.fill_parts();
                }
                Err(e) => sheet.show_error(&plain_error(failed, &e)),
            },
        );
    }

    /// Font > Add Code Ligatures: what `font add-code-ligatures` does, as one
    /// undo step. The status line reports what was added, and what the
    /// font's letters could not draw.
    fn add_code_ligatures(&self) {
        let failed = tr!("Could not add the code ligatures");
        let addition = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                drop(guard);
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            loveletter_font::code_ligatures::add_standard_set(session.font())
        };
        let a = match addition {
            Ok(a) => a,
            Err(e) => {
                self.set_status(&plain_error(failed, &e));
                return;
            }
        };
        let op = a.op.clone();
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    let skipped: Vec<String> = a.skipped.iter().map(|s| s.glyph.clone()).collect();
                    this.refresh();
                    this.set_status(&ids::code_ligatures_line(
                        a.added.len(),
                        a.replaced.len(),
                        &skipped,
                    ));
                    // The new glyphs are at the end of a long grid: show them.
                    if let Some(first) = a.added.first() {
                        this.reveal_group_in_grid(first);
                    }
                }
                Err(e) => this.set_status(&plain_error(failed, &e)),
            },
        );
    }

    /// Font > Link Look-alikes: what `font link-lookalikes` does, as one
    /// undo step. The status line reports how many were linked, and which
    /// look-alikes are drawn their own way and so were left alone.
    /// Font > Space All Glyphs: `font space` over the whole font, by the
    /// rule that the font was last spaced with as a whole, as one undo step.
    fn space_font(&self) {
        let failed = tr!("Could not space the font");
        let worked = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                drop(guard);
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            let font = session.font();
            let tightness = font.spacing.map_or(0.6, |run| run.tightness);
            loveletter_font::space_font(
                font,
                loveletter_font::model::SpacingRun { tightness },
                None,
            )
            .map(|spaced| (spaced, tightness))
        };
        let (spaced, tightness) = match worked {
            Ok(worked) => worked,
            Err(e) => {
                self.set_status(&plain_error(failed, &e));
                return;
            }
        };
        let n = spaced.spaced.len();
        if spaced.ops.is_empty() {
            self.set_status(tr!("Nothing to space: draw or accept glyphs first."));
            return;
        }
        let op = loveletter_font::Op::Batch {
            label: Some(format!("space {n} glyphs")),
            ops: spaced.ops,
        };
        self.edit(
            move |session| session.execute(op).map(|_| true),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_rekern();
                    this.set_status(&ids::space_font_line(n, tightness));
                }
                Err(e) => this.set_status(&plain_error(failed, &e)),
            },
        );
    }

    /// Font > Redraw All Glyphs: `font redraw`, off the main thread (drawing
    /// a whole font takes seconds), as one undo step.
    fn redraw_font(&self) {
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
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

    fn link_look_alikes(&self) {
        let failed = tr!("Could not link the look-alikes");
        let found = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                drop(guard);
                self.set_status(tr!("Open or create a font first."));
                return;
            };
            loveletter_font::look_alikes::link_look_alikes(session.font())
        };
        let found = match found {
            Ok(found) => found,
            Err(e) => {
                self.set_status(&plain_error(failed, &e));
                return;
            }
        };
        let op = found.op.clone();
        self.edit(
            move |session| match op {
                Some(op) => session.execute(op).map(|_| true),
                None => Ok(false),
            },
            move |this, outcome| match outcome {
                Ok(linked) => {
                    let different: Vec<String> =
                        found.different.iter().map(|d| d.glyph.clone()).collect();
                    if linked {
                        this.refresh();
                        this.show_rekern();
                    }
                    this.set_status(&ids::look_alikes_line(found.linked.len(), &different));
                }
                Err(e) => this.set_status(&plain_error(failed, &e)),
            },
        );
    }

    /// Glyph > Marks in Glyph…: the sheet over the field's glyph.
    fn show_placements_sheet(&self) {
        if self.ivars().placements.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::placements::PlacementsSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().placements.borrow_mut() = Some((sheet, name));
        self.fill_placements(None);
    }

    /// Show the glyph's placed marks and the font's marks. When `select` is
    /// given, choose the placement at that component.
    fn fill_placements(&self, select: Option<usize>) {
        let Some((sheet, glyph)) = self.ivars().placements.borrow().clone() else {
            return;
        };
        let guard = self.ivars().session.borrow();
        let Some(session) = guard.as_ref() else {
            return;
        };
        let placed =
            loveletter_font::shapes::placements(session.font(), &glyph).unwrap_or_default();
        let marks: Vec<String> = loveletter_font::shapes::mark_list(session.font())
            .into_iter()
            .map(|m| m.name)
            .collect();
        sheet.fill(&placed, &marks, select);
    }

    fn show_chosen_placement(&self) {
        let Some((sheet, glyph)) = self.ivars().placements.borrow().clone() else {
            return;
        };
        let guard = self.ivars().session.borrow();
        let Some(session) = guard.as_ref() else {
            return;
        };
        if let Some(p) = sheet.chosen_placement().and_then(|i| {
            loveletter_font::shapes::placements(session.font(), &glyph)
                .ok()?
                .into_iter()
                .find(|p| p.index == i)
        }) {
            sheet.show(&p);
        }
    }

    fn close_placements_sheet(&self) {
        let Some((sheet, _)) = self.ivars().placements.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Place, move or remove a mark: the ops that `glyph place-mark`, a moved
    /// placement and `glyph remove-mark` make, one undo step each. The sheet
    /// stays up, with the list brought up to date.
    fn change_placement(&self, action: ids::PlacementAction) {
        let Some((sheet, glyph)) = self.ivars().placements.borrow().clone() else {
            return;
        };
        let chosen = sheet.chosen_placement();
        let fields = sheet.read();
        let failed = tr!("Could not place the mark");
        let op = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let font = session.font();
            let placed = loveletter_font::shapes::placements(font, &glyph).unwrap_or_default();
            let chosen_mark = chosen
                .and_then(|i| placed.iter().find(|p| p.index == i))
                .map(|p| p.mark.clone());
            match action {
                ids::PlacementAction::Placed => {
                    let Some(mark) = sheet.chosen_mark() else {
                        sheet.show_error(tr!(
                            "Define a mark first with Font \u{203a} Marks\u{2026}"
                        ));
                        return;
                    };
                    let (at, scale, rotate) = match fields {
                        Ok(f) => f,
                        Err(text) => {
                            sheet.show_error(&text);
                            return;
                        }
                    };
                    loveletter_font::shapes::place_mark_op(font, &glyph, &mark, at, scale, rotate)
                        .map(|op| (op, mark, Some(placed.len())))
                }
                ids::PlacementAction::Moved | ids::PlacementAction::Removed => {
                    let (Some(index), Some(mark)) = (chosen, chosen_mark) else {
                        sheet.show_error(tr!("Choose a placed mark first."));
                        return;
                    };
                    if action == ids::PlacementAction::Moved {
                        let (at, scale, rotate) = match fields {
                            Ok(f) => f,
                            Err(text) => {
                                sheet.show_error(&text);
                                return;
                            }
                        };
                        loveletter_font::shapes::move_placement_op(
                            font, &glyph, index, at, scale, rotate,
                        )
                        .map(|op| (op, mark, Some(index)))
                    } else {
                        loveletter_font::shapes::remove_placements_op(font, &glyph, &[index])
                            .map(|op| (op, mark, None))
                    }
                }
            }
        };
        let (op, mark, select): (Op, String, Option<usize>) = match op {
            Ok(op) => op,
            Err(e) => {
                sheet.show_error(&plain_error(failed, &e));
                return;
            }
        };
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    // A new placement is the glyph's last component.
                    let select = match action {
                        ids::PlacementAction::Placed => {
                            let guard = this.ivars().session.borrow();
                            guard.as_ref().and_then(|s| {
                                s.font().glyph(&glyph).ok().map(|g| g.components.len() - 1)
                            })
                        }
                        _ => select,
                    };
                    this.set_last_change(&ids::placement_line(action, &mark, &glyph));
                    this.refresh();
                    this.fill_placements(select);
                }
                Err(e) => sheet.show_error(&plain_error(failed, &e)),
            },
        );
    }

    /// Glyph > Sidebearings…: the sheet, empty, so that an empty side keeps
    /// its current value.
    fn show_sidebearings_sheet(&self) {
        if self.ivars().sidebearings.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        if self.field_glyph_name().is_none() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = SidebearingsSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().sidebearings.borrow_mut() = Some(sheet);
    }

    fn close_sidebearings_sheet(&self) {
        let Some(sheet) = self.ivars().sidebearings.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    fn apply_sidebearings(&self) {
        let Some(sheet) = self.ivars().sidebearings.borrow().clone() else {
            return;
        };
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let left = parse_optional::<f64>(&sheet.left.stringValue().to_string());
        let right = parse_optional::<f64>(&sheet.right.stringValue().to_string());
        if left.is_none() && right.is_none() {
            sheet.show_error(tr!("Write the left side, the right side, or both."));
            return;
        }
        let watch = self.watch_relatives(&name);
        self.glyph_sheet_op(
            Op::SetSidebearings {
                glyph: name,
                left,
                right,
            },
            tr!("Could not set the sidebearings"),
            &sheet,
            move |this| {
                this.close_sidebearings_sheet();
                this.add_relatives_left_behind(watch.as_ref());
            },
        );
    }

    /// Glyph > Transform…: the sheet, with both scales empty, so that a
    /// direction left empty keeps its size.
    fn show_transform_sheet(&self) {
        if self.ivars().transform.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        if self.field_glyph_name().is_none() {
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = TransformSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().transform.borrow_mut() = Some(sheet);
    }

    fn close_transform_sheet(&self) {
        let Some(sheet) = self.ivars().transform.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Apply in the Transform sheet: what `glyph transform` does. Once the
    /// change is in, the last-change line says how the advance and the width
    /// of the ink moved, as the command's `transformed` reply does.
    fn apply_transform(&self) {
        let Some(sheet) = self.ivars().transform.borrow().clone() else {
            return;
        };
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let scale = |field: &NSTextField| -> Result<Option<f64>, ()> {
            let text = field.stringValue().to_string();
            match text.trim() {
                "" => Ok(None),
                text => text.parse::<f64>().map(Some).map_err(|_| ()),
            }
        };
        let (Ok(scale_x), Ok(scale_y)) = (scale(&sheet.scale_x), scale(&sheet.scale_y)) else {
            sheet.show_error(tr!("Write each scale as a number, such as 0.9."));
            return;
        };
        if scale_x.is_none() && scale_y.is_none() {
            sheet.show_error(tr!("Write a scale across, a scale up, or both."));
            return;
        }
        let before = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().glyph(&name).ok().cloned());
        let op = Op::TransformGlyph {
            glyph: name.clone(),
            scale_x: scale_x.unwrap_or(1.0),
            scale_y: scale_y.unwrap_or(1.0),
            about: sheet.about(),
        };
        self.glyph_sheet_op(op, tr!("Could not scale the glyph"), &sheet, move |this| {
            this.close_transform_sheet();
            let moved = before.and_then(|before| {
                let guard = this.ivars().session.borrow();
                let after = guard.as_ref()?.font().glyph(&name).ok()?;
                loveletter_font::glyph_transform::Transformed::between(&before, after)
                    .ok()
                    .flatten()
            });
            if let Some(moved) = moved {
                this.set_last_change(&ids::transformed_line(&name, &moved));
            }
        });
    }

    /// Glyph > Unicode…: the sheet, filled with the glyph's code points.
    fn show_unicodes_sheet(&self) {
        if self.ivars().unicodes.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let current = {
            let guard = self.ivars().session.borrow();
            guard
                .as_ref()
                .and_then(|s| s.font().glyph(&name).ok())
                .map(|g| {
                    g.unicodes
                        .iter()
                        .map(|c| format!("U+{:04X}", *c as u32))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default()
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = UnicodesSheet::new(self.mtm(), self, &current);
        begin_sheet(window, &sheet.window);
        *self.ivars().unicodes.borrow_mut() = Some(sheet);
    }

    fn close_unicodes_sheet(&self) {
        let Some(sheet) = self.ivars().unicodes.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    fn apply_unicodes(&self) {
        let Some(sheet) = self.ivars().unicodes.borrow().clone() else {
            return;
        };
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let unicodes =
            match loveletter_font::parse_code_points(&sheet.unicodes.stringValue().to_string()) {
                Ok(unicodes) => unicodes,
                Err(e) => {
                    sheet.show_error(&plain_error(tr!("Could not set the code points"), &e));
                    return;
                }
            };
        self.glyph_sheet_op(
            Op::SetUnicodes {
                glyph: name,
                unicodes,
            },
            tr!("Could not set the code points"),
            &sheet,
            |this| this.close_unicodes_sheet(),
        );
    }

    /// Glyph > Anchors…: the sheet, filled with the glyph's anchors as JSON.
    fn show_anchors_sheet(&self) {
        if self.ivars().anchors.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let current = {
            let guard = self.ivars().session.borrow();
            guard
                .as_ref()
                .and_then(|s| s.font().glyph(&name).ok())
                .and_then(|g| {
                    serde_json::to_string(&loveletter_font::mark_seating::anchors_to_edit(g)).ok()
                })
                .unwrap_or_else(|| "[]".to_owned())
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = AnchorsSheet::new(self.mtm(), self, &current);
        begin_sheet(window, &sheet.window);
        *self.ivars().anchors.borrow_mut() = Some(sheet);
    }

    fn close_anchors_sheet(&self) {
        let Some(sheet) = self.ivars().anchors.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    fn apply_anchors(&self) {
        let Some(sheet) = self.ivars().anchors.borrow().clone() else {
            return;
        };
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let text = sheet.anchors.stringValue().to_string();
        let anchors: Vec<Anchor> = match text.trim() {
            "" => Vec::new(),
            t => match serde_json::from_str(t) {
                Ok(anchors) => anchors,
                Err(e) => {
                    sheet.show_error(&trf!("Anchors is not valid JSON: {}", e));
                    return;
                }
            },
        };
        self.glyph_sheet_op(
            Op::SetAnchors {
                glyph: name,
                anchors,
            },
            tr!("Could not set the anchors"),
            &sheet,
            |this| this.close_anchors_sheet(),
        );
    }

    /// Glyph > Shaping…: the sheet, filled with the joins the glyph makes.
    fn show_shaping_sheet(&self) {
        if self.ivars().shaping.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let current = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().glyph(&name).ok())
            .and_then(|g| g.shaping);
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = ShapingSheet::new(self.mtm(), self, current);
        begin_sheet(window, &sheet.window);
        *self.ivars().shaping.borrow_mut() = Some(sheet);
    }

    fn close_shaping_sheet(&self) {
        let Some(sheet) = self.ivars().shaping.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Apply (`keep`) writes the checkboxes' descriptor; Clear writes none,
    /// as `glyph set-shaping --none` does.
    fn apply_shaping(&self, keep: bool) {
        let Some(sheet) = self.ivars().shaping.borrow().clone() else {
            return;
        };
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let shaping = keep.then(|| sheet.shaping());
        self.glyph_sheet_op(
            Op::SetShaping {
                glyph: name,
                shaping,
            },
            tr!("Could not set the shaping"),
            &sheet,
            |this| this.close_shaping_sheet(),
        );
    }

    /// Glyph > Reordering…: the sheet, filled with the form the glyph is.
    fn show_reordering_sheet(&self) {
        if self.ivars().reordering.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let current = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .and_then(|s| s.font().glyph(&name).ok())
            .and_then(|g| g.reordering.clone());
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = ReorderingSheet::new(self.mtm(), self, current.as_ref());
        begin_sheet(window, &sheet.window);
        *self.ivars().reordering.borrow_mut() = Some(sheet);
    }

    fn close_reordering_sheet(&self) {
        let Some(sheet) = self.ivars().reordering.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Apply (`keep`) writes the fields' descriptor; Clear writes none, as
    /// `glyph set-reordering --none` does. The op reports whether the
    /// descriptor is exactly one form, and the sheet shows its words.
    fn apply_reordering(&self, keep: bool) {
        let Some(sheet) = self.ivars().reordering.borrow().clone() else {
            return;
        };
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let reordering = keep.then(|| sheet.reordering());
        self.glyph_sheet_op(
            Op::SetReordering {
                glyph: name,
                reordering,
            },
            tr!("Could not set the reordering"),
            &sheet,
            |this| this.close_reordering_sheet(),
        );
    }

    /// Glyph > Make Alternate…: the sheet for the selected glyph. When the
    /// glyph is already an alternate, it is filled with what the glyph stands in for.
    fn show_alternate_sheet(&self) {
        if self.ivars().alternate.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(name) = self.field_glyph_name() else {
            return;
        };
        let start = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let font = session.font();
            font.glyph(&name).map(|g| {
                // `U.salt` proposes `U`, when the font has one.
                let proposed_of = name
                    .split_once('.')
                    .map(|(base, _)| base)
                    .filter(|base| font.glyphs.contains_key(*base))
                    .unwrap_or_default()
                    .to_owned();
                crate::alternate::AlternateStart {
                    glyph: name.clone(),
                    current: g.alternate.clone(),
                    proposed_of,
                    set_names: font.feature_names.clone(),
                }
            })
        };
        let start = match start {
            Ok(start) => start,
            Err(e) => {
                self.set_status(&plain_error(tr!("Could not make the alternate"), &e));
                return;
            }
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::alternate::AlternateSheet::new(
            self.mtm(),
            self,
            ProtocolObject::from_ref(self),
            &start,
        );
        begin_sheet(window, &sheet.window);
        *self.ivars().alternate.borrow_mut() = Some(sheet);
        self.follow_alternate_sheet();
    }

    fn close_alternate_sheet(&self) {
        let Some(sheet) = self.ivars().alternate.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Check the sheet's base against the font as it is typed. A base set
    /// from outside posts no notification, so the tick checks as well.
    fn follow_alternate_sheet(&self) {
        let Some(sheet) = self.ivars().alternate.borrow().clone() else {
            return;
        };
        let guard = self.ivars().session.borrow();
        let Some(session) = guard.as_ref() else {
            return;
        };
        sheet.follow(|name| session.font().glyphs.contains_key(name));
    }

    /// Make Alternate (`make`) is `glyph alternate --of --feature [--name]`;
    /// Remove Alternate is `--remove`. Either way it is one undo step,
    /// accented alternates included, and the status row reports what changed.
    fn apply_alternate(&self, make: bool) {
        let Some(sheet) = self.ivars().alternate.borrow().clone() else {
            return;
        };
        let failed = if make {
            tr!("Could not make the alternate")
        } else {
            tr!("Could not remove the alternate")
        };
        let built = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            if make {
                loveletter_font::alternates::alternate_op_in(
                    session.font(),
                    &sheet.glyph,
                    &sheet.of(),
                    sheet.feature(),
                    sheet.language().as_deref(),
                    sheet.set_name().as_deref(),
                )
            } else {
                loveletter_font::alternates::remove_alternate_op(session.font(), &sheet.glyph)
            }
        };
        let (op, change) = match built {
            Ok(built) => built,
            Err(e) => {
                sheet.show_error(&plain_error(failed, &e));
                return;
            }
        };
        let glyph = sheet.glyph.clone();
        self.glyph_sheet_op(op, failed, &sheet, move |this| {
            this.close_alternate_sheet();
            this.set_status(&ids::alternate_line(&change));
            // The grid shows the glyph that the change was about, wherever it is.
            this.reveal_in_grid(&glyph);
        });
    }

    /// The file that the open font is kept in, by which the preview's
    /// features are remembered: the family's designspace, or the style's UFO.
    fn open_font_file(&self) -> Option<PathBuf> {
        self.ivars().session.borrow().as_ref().map(|s| {
            let store = s.store();
            store
                .designspace_path()
                .unwrap_or_else(|| store.ufo_path())
                .to_path_buf()
        })
    }

    /// Whether the Vertical box is ticked: the preview is a column.
    fn preview_vertical_on(&self) -> bool {
        self.ivars()
            .preview_vertical
            .get()
            .is_some_and(|b| b.state() == objc2_app_kit::NSControlStateValueOn)
    }

    /// The features the preview has on for the open font, in the order
    /// they apply, and the language its text is in.
    fn preview_features_on(&self) -> PreviewFeatures {
        let Some(file) = self.open_font_file() else {
            return PreviewFeatures::default();
        };
        self.ivars()
            .preview_features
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
        edit(
            self.ivars()
                .preview_features
                .borrow_mut()
                .entry(file)
                .or_default(),
        );
        self.update_preview();
    }

    /// The preview's Features button opens a popover. It holds one checkbox
    /// per feature that the font has alternates for, a language popup when
    /// the font has forms for a language, and Add Standard Features. While the
    /// font has no alternates, it shows a hint. Pressed again, the button closes it.
    fn show_preview_features(&self) {
        let open = self.ivars().features_popover.borrow_mut().take();
        if let Some(open) = open
            && open.isShown()
        {
            open.close();
            return;
        }
        // A click on the button while the popover is up closes it on the way
        // down (it is transient) and presses the button on the way up. That
        // press is the same click, so the popover stays shut.
        let closed_by = self.ivars().features_closed_by.take();
        if closed_by.is_some() && closed_by == click_number(self.mtm()) {
            return;
        }
        let Some(button) = self.ivars().features_button.get() else {
            return;
        };
        let mtm = self.mtm();
        let all = self
            .ivars()
            .session
            .borrow()
            .as_ref()
            .map(|s| loveletter_font::alternates::features(s.font()))
            .unwrap_or_default();
        // `locl` follows the language of the text, not a checkbox, so its
        // languages go in a popup of their own.
        let locl = loveletter_font::AlternateFeature::Locl.tag();
        let languages: Vec<String> = all
            .iter()
            .filter(|f| f.tag == locl)
            .filter_map(|f| f.language.clone())
            .collect();
        let summaries: Vec<_> = all.into_iter().filter(|f| f.tag != locl).collect();
        let (on, language) = self.preview_features_on();
        let order = loveletter_font::feature_order();
        let width = 300.0;
        let row = 26.0;
        let pad = 12.0;
        let empty = summaries.is_empty() && languages.is_empty();
        let rows = summaries.len() + usize::from(!languages.is_empty()) + 1;
        let height = rows as f64 * row + 2.0 * pad + if empty { 40.0 } else { 0.0 };
        let content = objc2_app_kit::NSView::initWithFrame(
            objc2_app_kit::NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
        );
        content
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::PREVIEW_FEATURES_POPOVER)));
        content.setAccessibilityLabel(Some(&NSString::from_str(tr!("Alternates in the preview"))));
        let row_y = |i: usize| height - pad - (i as f64 + 1.0) * row;
        if empty {
            let hint = NSTextField::wrappingLabelWithString(
                &NSString::from_str(tr!(
                    "No alternates yet. Glyph \u{203a} Make Alternate\u{2026} adds one."
                )),
                mtm,
            );
            hint.setFrame(NSRect::new(
                NSPoint::new(pad, pad + row + 4.0),
                NSSize::new(width - 2.0 * pad, height - 2.0 * pad - row - 4.0),
            ));
            hint.setTextColor(Some(&NSColor::secondaryLabelColor()));
            hint.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PREVIEW_FEATURES_EMPTY)));
            content.addSubview(&hint);
        }
        let tag_width = 48.0;
        for (i, summary) in summaries.iter().enumerate() {
            let Ok(feature) = loveletter_font::AlternateFeature::parse(&summary.tag) else {
                continue;
            };
            let y = row_y(i);
            // SAFETY: the delegate implements `previewFeatureToggled:` and
            // outlives the popover.
            let check = unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &NSString::from_str(&ids::feature_display_name(summary)),
                    Some(self),
                    Some(sel!(previewFeatureToggled:)),
                    mtm,
                )
            };
            check.setFrame(NSRect::new(
                NSPoint::new(pad, y),
                NSSize::new(width - 2.0 * pad - tag_width - 4.0, row - 4.0),
            ));
            check.setState(if on.contains(&feature) {
                objc2_app_kit::NSControlStateValueOn
            } else {
                objc2_app_kit::NSControlStateValueOff
            });
            check.setTag(order.iter().position(|f| *f == feature).unwrap_or(0) as NSInteger);
            check.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::preview_feature(
                &summary.tag,
            ))));
            let tag = NSTextField::labelWithString(&NSString::from_str(&summary.tag), mtm);
            tag.setFrame(NSRect::new(
                NSPoint::new(width - pad - tag_width, y + 2.0),
                NSSize::new(tag_width, row - 8.0),
            ));
            tag.setAlignment(NSTextAlignment::Right);
            tag.setTextColor(Some(&NSColor::secondaryLabelColor()));
            content.addSubview(&check);
            content.addSubview(&tag);
        }
        if !languages.is_empty() {
            let y = row_y(summaries.len());
            let caption_width = 80.0;
            let caption = crate::form::caption(
                mtm,
                tr!("Language:"),
                pad,
                y,
                caption_width,
                NSTextAlignment::Left,
            );
            let popup = objc2_app_kit::NSPopUpButton::initWithFrame_pullsDown(
                objc2_app_kit::NSPopUpButton::alloc(mtm),
                NSRect::new(
                    NSPoint::new(pad + caption_width, y - 2.0),
                    NSSize::new(width - 2.0 * pad - caption_width, 26.0),
                ),
                false,
            );
            popup.addItemWithTitle(&NSString::from_str(ids::preview_language_none()));
            for l in &languages {
                popup.addItemWithTitle(&NSString::from_str(&ids::locale_title(l)));
            }
            let selected = language
                .as_ref()
                .and_then(|l| languages.iter().position(|x| x == l))
                .map_or(0, |i| i + 1);
            popup.selectItemAtIndex(selected as NSInteger);
            popup.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PREVIEW_LANGUAGE)));
            popup.setAccessibilityLabel(Some(&NSString::from_str(tr!(
                "Language of the preview text"
            ))));
            // SAFETY: the delegate implements `previewLanguageChanged:` and
            // outlives the popover.
            unsafe {
                popup.setTarget(Some(self));
                popup.setAction(Some(sel!(previewLanguageChanged:)));
            }
            content.addSubview(&caption);
            content.addSubview(&popup);
        }
        // Standard features that the font's own glyphs can provide, one press away.
        // SAFETY: the delegate implements `showAddFeatures:` and outlives the popover.
        let add = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Add Standard Features\u{2026}")),
                Some(self),
                Some(sel!(showAddFeatures:)),
                mtm,
            )
        };
        add.setFrame(NSRect::new(
            NSPoint::new(pad - 6.0, pad - 4.0),
            NSSize::new(width - 2.0 * pad + 12.0, row + 4.0),
        ));
        add.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PREVIEW_ADD_FEATURES)));
        content.addSubview(&add);

        let controller = objc2_app_kit::NSViewController::new(mtm);
        controller.setView(&content);
        let popover = objc2_app_kit::NSPopover::new(mtm);
        popover.setContentViewController(Some(&controller));
        popover.setContentSize(NSSize::new(width, height));
        popover.setBehavior(objc2_app_kit::NSPopoverBehavior::Transient);
        popover.setDelegate(Some(ProtocolObject::from_ref(self)));
        let testing = std::env::var("LOVELETTER_UI_TEST").is_ok();
        popover.setAnimates(!testing);
        popover.showRelativeToRect_ofView_preferredEdge(
            button.bounds(),
            button,
            objc2_foundation::NSRectEdge::MaxY,
        );
        // A blackbox run keeps every window out of sight, including the popover.
        if testing {
            if let Some(window) = content.window() {
                window.setAlphaValue(0.0);
            }
            hand_back_focus_under_test(mtm);
        }
        *self.ivars().features_popover.borrow_mut() = Some(popover);
    }

    fn close_preview_features(&self) {
        if let Some(open) = self.ivars().features_popover.borrow_mut().take() {
            open.close();
        }
    }

    /// A feature's checkbox in the popover: the preview lays out with its
    /// alternates on or off, as `layout --features` does.
    fn toggle_preview_feature(&self, sender: Option<&AnyObject>) {
        let Some(check) = sender.and_then(|s| s.downcast_ref::<NSButton>()) else {
            return;
        };
        let order = loveletter_font::feature_order();
        let Some(feature) = usize::try_from(check.tag())
            .ok()
            .and_then(|i| order.get(i).copied())
        else {
            return;
        };
        let on = check.state() == objc2_app_kit::NSControlStateValueOn;
        self.edit_preview_features(|(set, _)| {
            set.retain(|f| *f != feature);
            if on {
                set.push(feature);
                set.sort_by_key(|f| order.iter().position(|o| o == f));
            }
        });
    }

    /// The popover's language popup: the preview's text is in that language,
    /// so its own forms (`locl`) apply, as with `layout --language`.
    fn change_preview_language(&self, sender: Option<&AnyObject>) {
        let Some(popup) = sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSPopUpButton>())
        else {
            return;
        };
        let language = (popup.indexOfSelectedItem() > 0)
            .then(|| popup.titleOfSelectedItem().map(|t| t.to_string()))
            .flatten()
            .and_then(|title| ids::language_of_title(&title))
            .map(str::to_owned);
        self.edit_preview_features(|(_, l)| *l = language);
    }

    /// Font > Add Standard Features… (or the button in the preview's
    /// popover): the sheet, with nothing ticked.
    fn show_add_features_sheet(&self) {
        self.close_preview_features();
        if self.ivars().add_features.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font first."));
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::add_features::AddFeaturesSheet::new(self.mtm(), self);
        begin_sheet(window, &sheet.window);
        *self.ivars().add_features.borrow_mut() = Some(sheet);
    }

    fn close_add_features_sheet(&self) {
        let Some(sheet) = self.ivars().add_features.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Add: `font features add` with the ticked features, as one undo step.
    /// The sheet stays up and reports what was made and what is left to draw
    /// by hand, and the status row reports it too.
    fn apply_add_features(&self) {
        let Some(sheet) = self.ivars().add_features.borrow().clone() else {
            return;
        };
        let chosen = sheet.chosen();
        if chosen.is_empty() {
            sheet.show_error(tr!("Tick the features to make."));
            return;
        }
        let failed = tr!("Could not add the features");
        let built = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            loveletter_font::feature_forms::add_features_op(session.font(), &chosen)
        };
        let (op, added) = match built {
            Ok(built) => built,
            Err(e) => {
                sheet.show_error(&plain_error(failed, &e));
                return;
            }
        };
        let shown = sheet.clone();
        self.glyph_sheet_op(op, failed, &sheet, move |this| {
            let line = ids::features_added_line(&added);
            shown.show_made(&line);
            this.set_status(&line);
        });
    }

    /// Kern > Set Pair…: the sheet for one pair.
    fn show_kern_sheet(&self) {
        if self.ivars().kern.borrow().is_some() {
            return;
        }
        if self.ivars().session.borrow().is_none() {
            self.set_status(tr!("Open or create a font to kern it."));
            return;
        }
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = KernSetSheet::new(self.mtm(), self);
        // The pair is drawn at the value as it is typed. The delegate
        // receives the fields' changes, and the tick catches a value set from
        // outside the field editor.
        for field in sheet.fields() {
            // SAFETY: the delegate outlives the sheet and its fields; AppKit
            // keeps the delegate unretained, as it does the preview field's.
            unsafe { field.setDelegate(Some(ProtocolObject::from_ref(self))) };
        }
        begin_sheet(window, &sheet.window);
        *self.ivars().kern.borrow_mut() = Some(sheet);
        self.follow_kern_sheet();
    }

    /// Draw the Set Kern Pair sheet's pair at the typed value, writing
    /// nothing. This is what `kern try` draws for one value: the pair's two
    /// glyphs with that kern between them (a column in Vertical mode, as
    /// `kern set --vertical` would write it). Draws nothing while the fields
    /// do not yet name two glyphs that the font draws.
    fn follow_kern_sheet(&self) {
        let Some(sheet) = self.ivars().kern.borrow().clone() else {
            return;
        };
        let (left, right, value) = sheet.typed();
        let (left, right) = (left.trim(), right.trim());
        let kern = value.trim().parse::<f64>().unwrap_or(0.0);
        let vertical = sheet.vertical();
        let drawn = self.ivars().session.borrow().as_ref().and_then(|session| {
            let font = session.font();
            if vertical {
                return column_pair_scene(font, left, right, kern);
            }
            if !(font.glyphs.contains_key(left) && font.glyphs.contains_key(right)) {
                return None;
            }
            let layout = loveletter_font::layout_pair(font, left, right, kern);
            let scene = loveletter_render::text_scene(
                font,
                &layout,
                &loveletter_render::SceneOptions::SHAPE,
            )
            .ok()?;
            Some((scene, loveletter_render::layout_sha(font, &layout)))
        });
        match drawn {
            Some((scene, sha)) => {
                let value = if vertical {
                    ids::preview_column_value(&sha)
                } else {
                    ids::preview_value(&sha)
                };
                sheet.draw(Some(scene), &value);
            }
            None => sheet.draw(None, &ids::preview_value("-")),
        }
    }

    /// A field of the Set Kern Pair sheet set from outside the field editor
    /// (accessibility, scripts) posts no notification, so the tick draws the
    /// pair with it.
    fn follow_kern_sheet_fields(&self) {
        let behind = self
            .ivars()
            .kern
            .borrow()
            .as_ref()
            .is_some_and(KernSetSheet::behind);
        if behind {
            self.follow_kern_sheet();
        }
    }

    /// Keep Only This Pair: undo the hand pair's change, including every pair
    /// that its voice kerned again. Then set the pair again with the kerning
    /// left as it is, as `kern set --no-rekern` does. The result is one
    /// change in place of the other.
    fn keep_only_kern_pair(&self) {
        let Some(sheet) = self.ivars().kern.borrow().clone() else {
            return;
        };
        let Some(applied) = sheet.take_applied() else {
            return;
        };
        let (left, right, rekerned, op, id) = (
            applied.left.clone(),
            applied.right.clone(),
            applied.rekerned,
            applied.op,
            applied.id,
        );
        self.edit(
            move |session| {
                session.undo(&[id])?;
                session.set_rekern(false);
                let outcome = session.execute(op);
                session.set_rekern(true);
                outcome.map(|_| ())
            },
            move |this, outcome| match outcome {
                Ok(()) => {
                    sheet.show_kept_only(&ids::kern_set_kept_only_line(&left, &right, rekerned));
                    this.show_newest_change();
                    this.refresh();
                }
                Err(e) => {
                    // The pair's change could not be kept alone. The button
                    // stays for another try. The font may have moved (the undo
                    // lands before the refusal), so the window shows the font
                    // as it is.
                    sheet.show_error(&plain_error(tr!("Could not set the pair"), &e));
                    sheet.hide_keep_only();
                    this.refresh();
                }
            },
        );
    }

    fn close_kern_sheet(&self) {
        let Some(sheet) = self.ivars().kern.borrow_mut().take() else {
            return;
        };
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    fn apply_kern(&self) {
        let Some(sheet) = self.ivars().kern.borrow().clone() else {
            return;
        };
        let left = sheet.left.stringValue().to_string();
        let right = sheet.right.stringValue().to_string();
        let value = sheet.value.stringValue().to_string();
        if left.trim().is_empty() || right.trim().is_empty() {
            sheet.show_error(tr!("Name both glyphs of the pair."));
            return;
        }
        let Ok(value) = value.trim().parse::<f64>() else {
            sheet.show_error(tr!("Write the kern value as a number, like -40."));
            return;
        };
        if sheet.vertical() {
            self.apply_vertical_kern(&sheet, left.trim(), right.trim(), value);
            return;
        }
        // The same change that `kern set` makes, as the Spacing sheet's Set Kern does.
        let (left, right) = (left.trim().to_owned(), right.trim().to_owned());
        let op = match self.hand_pair_change(&left, &right, value) {
            Ok(Some(op)) => op,
            Ok(None) => return,
            Err(e) => {
                sheet.show_error(&plain_error(tr!("Could not set the pair"), &e));
                return;
            }
        };
        let again = op.clone();
        self.edit(
            move |session| {
                session.execute(op)?;
                // What the voice kerned again with the pair, and the change
                // itself, so that the sheet can name the first and undo the
                // second (`kern set`'s `rekerned_pairs`, `--no-rekern`).
                let moved = session.last_rekern_pairs().to_vec();
                let id = session.next_undo_redo()?.0.map(|entry| entry.id);
                Ok((moved, id))
            },
            move |this, outcome| match outcome {
                Ok((moved, id)) => {
                    this.refresh();
                    this.show_rekern();
                    match id {
                        // Pairs moved with the hand pair: the sheet stays up,
                        // names them, and offers to keep only the pair.
                        Some(id) if !moved.is_empty() => sheet.show_applied(
                            crate::kern::Applied {
                                op: again,
                                id,
                                left,
                                right,
                                rekerned: moved.len(),
                            },
                            &ids::kern_set_rekerned_line(&moved),
                        ),
                        _ => this.close_kern_sheet(),
                    }
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not set the pair"), &e)),
            },
        );
    }

    /// The Vertical mode of the Set Kern Pair sheet: `kern set --vertical`,
    /// as one undo step. No pair is kerned again, so the sheet closes once
    /// the pair is set, as the horizontal flow closes when nothing else moved.
    fn apply_vertical_kern(&self, sheet: &KernSetSheet, upper: &str, lower: &str, value: f64) {
        let op = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            match loveletter_font::vertical_kerning::hand_set_op(
                session.font(),
                upper,
                lower,
                value,
            ) {
                Ok((op, _)) => op,
                Err(e) => {
                    sheet.show_error(&plain_error(tr!("Could not set the pair"), &e));
                    return;
                }
            }
        };
        let sheet = sheet.clone();
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    this.refresh();
                    this.show_rekern();
                    this.close_kern_sheet();
                }
                Err(e) => sheet.show_error(&plain_error(tr!("Could not set the pair"), &e)),
            },
        );
    }

    /// Run a glyph-level op from a sheet. On success the sheet closes; on a
    /// refusal the reason stays in it.
    fn glyph_sheet_op(
        &self,
        op: Op,
        failed: &str,
        sheet: &(impl SheetError + Clone + 'static),
        close: impl FnOnce(&Delegate) + 'static,
    ) {
        let (failed, sheet) = (failed.to_owned(), sheet.clone());
        self.edit(
            move |session| session.execute(op),
            move |this, outcome| match outcome {
                Ok(_) => {
                    // The window shows the font first, then `close` reports what
                    // the change did, so the status line has the last word.
                    this.refresh();
                    this.show_rekern();
                    close(this);
                }
                Err(e) => sheet.show_error(&plain_error(&failed, &e)),
            },
        );
    }

    /// The family's other styles whose kerning does not follow their shapes,
    /// as the line after Auto Kern names them.
    fn other_styles_not_kerned(&self) -> String {
        let guard = self.ivars().session.borrow();
        let rows = guard
            .as_ref()
            .and_then(|s| s.store().other_styles_kerning().ok())
            .unwrap_or_default();
        ids::other_styles_not_kerned_line(&rows)
    }

    /// The sides of `letter` and its relatives before a change to its
    /// spacing (see `relatives::Watch`).
    fn watch_relatives(&self, letter: &str) -> Option<loveletter_font::relatives::Watch> {
        let guard = self.ivars().session.borrow();
        let session = guard.as_ref()?;
        Some(loveletter_font::relatives::Watch::before(
            session.font(),
            letter,
        ))
    }

    /// Name on the last-change line the relatives that the change left
    /// behind, as `glyph set-sidebearings` names them in its reply.
    fn add_relatives_left_behind(&self, watch: Option<&loveletter_font::relatives::Watch>) {
        let Some(watch) = watch else {
            return;
        };
        let behind = {
            let guard = self.ivars().session.borrow();
            guard
                .as_ref()
                .map(|s| watch.left_behind(s.font()))
                .unwrap_or_default()
        };
        let line = ids::relatives_left_behind_line(&behind);
        if !line.is_empty() {
            self.add_to_last_change(&line);
        }
    }

    fn set_status(&self, text: &str) {
        if let Some(status) = self.ivars().status.get() {
            status.setStringValue(&NSString::from_str(text));
        }
    }

    /// Make an edit of this window: run `work` on the open session (an op
    /// executed, a change undone), then run `then` with the outcome. The
    /// font is nearly always free, and then both run here and now.
    ///
    /// When another process holds the font (an agent in the middle of a
    /// save), `work` goes to a session of its own off the main thread. That
    /// session waits until the hold ends and then writes, as an agent's
    /// command would. Meanwhile the window keeps responding, and its status
    /// line reports that the font is held. `then` runs once the window has
    /// taken the edit in. What the edit kerned again and carried is shown as
    /// for an edit made in place. An edit made while another one waits is
    /// queued behind it, in order. Without a font, nothing happens.
    fn edit<R: Send + 'static>(
        &self,
        work: impl FnOnce(&mut FamilySession) -> loveletter_font::Result<R> + Send + 'static,
        then: impl FnOnce(&Delegate, loveletter_font::Result<R>) + 'static,
    ) {
        // A change that reshapes a stroke drops the outline corrections
        // anchored to it, as the CLI's reply names them under
        // `dropped_overrides`. The editor says so after the change, until
        // the next one.
        if let Some(editor) = self.ivars().editor.borrow().as_ref() {
            editor.view.clear_notice();
        }
        let work = move |session: &mut FamilySession| {
            let held = loveletter_font::outline_overrides::held(session.font());
            let done = work(session)?;
            let dropped = if held.is_empty() {
                Vec::new()
            } else {
                loveletter_font::outline_overrides::dropped_since(&held, session.font())
            };
            Ok((done, dropped))
        };
        let then = move |this: &Delegate,
                         outcome: loveletter_font::Result<(
            R,
            Vec<loveletter_font::outline_overrides::DroppedOverride>,
        )>| match outcome {
            Ok((done, dropped)) => {
                then(this, Ok(done));
                this.say_dropped(&dropped);
            }
            Err(e) => then(this, Err(e)),
        };
        let place = {
            let guard = self.ivars().session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let free = self.ivars().later_edits.borrow().is_empty() && font_is_free(session);
            if free { None } else { Some(session.place()) }
        };
        let Some(place) = place else {
            let (outcome, change) = {
                let mut guard = self.ivars().session.borrow_mut();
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

    /// [`Self::edit`] for work that always takes seconds (a rebuild that is
    /// written whole). It runs off the main thread from the start, behind
    /// the edits already waiting, under its own sheet that reports what it
    /// is doing. The status line is left alone.
    fn edit_off_main_thread<R: Send + 'static>(
        &self,
        work: impl FnOnce(&mut FamilySession) -> loveletter_font::Result<R> + Send + 'static,
        then: impl FnOnce(&Delegate, loveletter_font::Result<R>) + 'static,
    ) {
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        self.edit_later(place, work, then, false);
    }

    /// Queue `work` on a session of its own at `place` (see [`Self::edit`]).
    fn edit_later<R: Send + 'static>(
        &self,
        place: loveletter_format::SessionPlace,
        work: impl FnOnce(&mut FamilySession) -> loveletter_font::Result<R> + Send + 'static,
        then: impl FnOnce(&Delegate, loveletter_font::Result<R>) + 'static,
        says_held: bool,
    ) {
        // The outcome of the work travels back on a channel of its own, so
        // the queue can hold edits of every kind.
        let (send, outcome) = std::sync::mpsc::channel();
        let write = move || {
            // The session waits until the hold ends, however long it lasts.
            // An edit that the person made is never refused for having
            // waited, and the status line reports meanwhile that the font is held.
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
        // A write that ended without an answer (it stopped on a fault) is
        // reported as the edit's failure, as a refusal is. It is never
        // dropped without a word.
        let then = move |this: &Delegate| {
            let done = outcome.try_recv().unwrap_or_else(|_| {
                Err(loveletter_font::Error::new(
                    loveletter_font::ErrorCode::Internal,
                    tr!("the change stopped before it was written"),
                )
                .with_hint(tr!("Make the change again.")))
            });
            then(this, done);
        };
        self.ivars().later_edits.borrow_mut().push_back(LaterEdit {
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

    /// The tick: when no edit runs, start the edit at the front of the
    /// queue. Once its write is done and this window has taken it in, run
    /// what the action left to do and start the next edit. (The window has
    /// taken the write in when its position in the history reaches the
    /// write's; after ten seconds of looking, it goes on anyway.) From the
    /// first edit queued until the last is in, the status line reports that
    /// the font is held; then it shows its earlier text again.
    fn poll_later_edits(&self) {
        loop {
            let polled = {
                let mut queue = self.ivars().later_edits.borrow_mut();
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
                    if let Some(front) = self.ivars().later_edits.borrow_mut().front_mut() {
                        front.landed = Some(landed);
                    }
                }
                // Refused, or ended without an answer, so there is nothing to take in.
                Some(loveletter_font::Polled::Done(None) | loveletter_font::Polled::Stopped)
                | None => {}
            }
            let landed_at = self
                .ivars()
                .later_edits
                .borrow()
                .front()
                .and_then(|e| e.landed.as_ref().map(|l| l.cursor));
            if let Some(at) = landed_at {
                self.reload_now();
                let reached = self
                    .ivars()
                    .session
                    .borrow()
                    .as_ref()
                    .is_some_and(|s| s.cursor() >= at);
                let mut queue = self.ivars().later_edits.borrow_mut();
                let Some(front) = queue.front_mut() else {
                    return;
                };
                front.waited = front.waited.saturating_add(1);
                if !reached && front.waited <= LANDING_LOOKS {
                    return;
                }
            }
            let Some(edit) = self.ivars().later_edits.borrow_mut().pop_front() else {
                return;
            };
            if let Some(landed) = edit.landed {
                if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
                    session.record_carry(landed.carry, landed.only);
                }
                self.ivars()
                    .landed_rekern
                    .set(Some((landed.rekerned, landed.kerning_waited)));
            }
            self.show_font_free();
            if let Some(then) = edit.then {
                then(self);
            }
            self.ivars().landed_rekern.set(None);
            let next_says_held = match self.ivars().later_edits.borrow().front() {
                Some(next) => next.says_held,
                None => {
                    drop(self.ivars().later_edits.borrow());
                    self.after_write();
                    return;
                }
            };
            if next_says_held {
                self.show_font_held();
            }
        }
    }

    /// The status line reports that the font is held, until [`Self::show_font_free`].
    fn show_font_held(&self) {
        let mut before = self.ivars().status_before_wait.borrow_mut();
        if before.is_none() {
            *before = self
                .ivars()
                .status
                .get()
                .map(|status| status.stringValue().to_string());
        }
        drop(before);
        self.set_status(&ids::waiting_for_another_process_line());
    }

    /// The status line shows again what it showed before the font was held.
    fn show_font_free(&self) {
        if let Some(before) = self.ivars().status_before_wait.borrow_mut().take() {
            self.set_status(&before);
        }
    }

    /// Whether an edit of this window is being written off the main
    /// thread right now (see [`Self::edit`]).
    fn later_edit_running(&self) -> bool {
        self.ivars()
            .later_edits
            .borrow()
            .front()
            .is_some_and(|e| e.write.is_none() && e.landed.is_none())
    }

    /// Keep `session` as the open font, and have it report every wait that
    /// its edits make for another process (see `show_wait`).
    fn install_session(&self, mut session: FamilySession) {
        session.set_wait_notice(|notice| {
            if let Some(mtm) = MainThreadMarker::new()
                && let Some(delegate) =
                    WAIT_SHOWN.with(|w| w.borrow().delegate.as_ref().and_then(Weak::load))
            {
                let _ = mtm;
                delegate.show_wait(notice);
            }
        });
        *self.ivars().session.borrow_mut() = Some(session);
    }

    /// An edit of this window waits for another process's save. The status
    /// line reports this and is drawn now, since the edit holds the main
    /// thread until the font is free. Once the font is free, the line shows
    /// its earlier text again. A wait that was given up is followed by the
    /// edit's own plain error.
    fn show_wait(&self, notice: WaitNotice) {
        match notice {
            WaitNotice::Waiting { .. } => {
                let shown = self
                    .ivars()
                    .status
                    .get()
                    .map(|status| status.stringValue().to_string());
                WAIT_SHOWN.with(|w| {
                    let mut w = w.borrow_mut();
                    if w.status_before.is_none() {
                        w.status_before = shown;
                    }
                });
                self.set_status(&ids::waiting_for_another_process_line());
                if let Some(window) = self.ivars().window.get() {
                    window.displayIfNeeded();
                }
            }
            WaitNotice::Over { taken, .. } => {
                let before = WAIT_SHOWN.with(|w| w.borrow_mut().status_before.take());
                if taken && let Some(before) = before {
                    self.set_status(&before);
                }
            }
        }
    }
}

thread_local! {
    /// The delegate whose status line shows an edit's wait for another
    /// process, and what the line showed before the wait.
    static WAIT_SHOWN: RefCell<WaitShown> = RefCell::new(WaitShown::default());
}

#[derive(Default)]
struct WaitShown {
    delegate: Option<Weak<Delegate>>,
    status_before: Option<String>,
}

/// What `loveletter font new` does: a font started from the default template.
fn new_font_store(
    folder: &std::path::Path,
    family: &str,
    style: &str,
) -> loveletter_font::Result<UfoStore> {
    let template = loveletter_font::template::builtin(DEFAULT_TEMPLATE)?;
    let font =
        loveletter_font::Font::from_template(family, style, Metrics::default(), Some(&template))?;
    UfoStore::create(folder, &font)
}

const DEFAULT_TEMPLATE: &str = "latin-basic";

/// What a note is about, as the Notes sheet names it.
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

/// An error as a sentence for the UI: what happened, then what to do.
/// The voice that the font is kerned in, and where it comes from, as `kern
/// voice show` reports them: set on the font, fitted from its hand pairs
/// (one is enough), or the measure's own. For a font whose hand pairs cannot
/// be read, it is the voice set on the font, else the measure's own.
pub fn effective_voice_of(
    font: &loveletter_font::Font,
) -> (loveletter_font::Voice, loveletter_font::VoiceSource) {
    loveletter_font::effective_voice(font).unwrap_or((
        font.voice.unwrap_or_default(),
        if font.voice.is_some() {
            loveletter_font::VoiceSource::Set
        } else {
            loveletter_font::VoiceSource::Plain
        },
    ))
}

/// Where the font's kerning voice comes from, in one line.
pub fn voice_line_of(font: &loveletter_font::Font) -> String {
    ids::voice_line(effective_voice_of(font).1)
}

pub fn plain_error(what: &str, e: &Error) -> String {
    match &e.hint {
        // The font crates produce English text; the reason and the next step
        // are shown in the app's language.
        Some(hint) => trf!(
            "{}: {}. {}",
            what,
            loveletter_ui_text::message(&e.message),
            loveletter_ui_text::message(hint)
        ),
        None => trf!("{}: {}", what, loveletter_ui_text::message(&e.message)),
    }
}

/// A code point typed as `a` or `U+0041`, or `None` for an empty field.
fn parse_code_point(text: &str) -> Option<char> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let hex = text.strip_prefix("U+").or_else(|| text.strip_prefix("u+"));
    match hex {
        Some(digits) => u32::from_str_radix(digits, 16)
            .ok()
            .and_then(char::from_u32),
        None => text.chars().next(),
    }
}

/// A number typed in a field, or `None` for an empty field (which keeps the current value).
pub fn parse_optional<T: std::str::FromStr>(text: &str) -> Option<T> {
    let text = text.trim();
    if text.is_empty() {
        None
    } else {
        text.parse().ok()
    }
}

/// A number without a pointless `.0`, as the CLI writes it.
pub fn trim_number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// The click that the app is handling now, if it is handling one: a
/// mouse-down and its mouse-up share the number.
fn click_number(mtm: MainThreadMarker) -> Option<NSInteger> {
    let event = NSApplication::sharedApplication(mtm).currentEvent()?;
    let kind = event.r#type();
    let click = [
        objc2_app_kit::NSEventType::LeftMouseDown,
        objc2_app_kit::NSEventType::LeftMouseUp,
        objc2_app_kit::NSEventType::RightMouseDown,
        objc2_app_kit::NSEventType::RightMouseUp,
        objc2_app_kit::NSEventType::OtherMouseDown,
        objc2_app_kit::NSEventType::OtherMouseUp,
    ]
    .contains(&kind);
    // `eventNumber` is defined for mouse events only.
    click.then(|| event.eventNumber())
}

/// A sheet that reports a refusal in plain words, in place.
trait SheetError {
    fn show_error(&self, text: &str);
}

/// Every small sheet already has `show_error`; the trait simply calls it.
macro_rules! impl_sheet_error {
    ($($t:ty),* $(,)?) => {
        $(
            impl SheetError for $t {
                fn show_error(&self, text: &str) {
                    self.show_error(text);
                }
            }
        )*
    };
}
impl_sheet_error!(AdvanceSheet, SidebearingsSheet, UnicodesSheet, AnchorsSheet);
impl_sheet_error!(TransformSheet);
impl_sheet_error!(ApertureSheet);
impl_sheet_error!(ShapingSheet, ReorderingSheet);
impl_sheet_error!(crate::alternate::AlternateSheet);
impl_sheet_error!(crate::add_features::AddFeaturesSheet);

/// The lowercase word that every surface uses for a glyph's status.
fn status_word(status: loveletter_font::GlyphStatus) -> &'static str {
    match status {
        loveletter_font::GlyphStatus::Placeholder => "placeholder",
        loveletter_font::GlyphStatus::Derived => "derived",
        loveletter_font::GlyphStatus::Designed => "designed",
    }
}

/// The sealed-letter icon. A bundle carries it as `Loveletter.icns`, and
/// AppKit picks that up itself. An unbundled binary (cargo run, blackbox
/// tests) would show the generic Dock icon, so it gets the same picture here.
fn install_app_icon(app: &NSApplication) {
    let bundled = NSBundle::mainBundle()
        .pathForResource_ofType(Some(ns_string!("Loveletter")), Some(ns_string!("icns")))
        .is_some();
    if bundled {
        return;
    }
    static ICON_PNG: &[u8] = include_bytes!("../../../assets/icon-256.png");
    let data = NSData::with_bytes(ICON_PNG);
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        // SAFETY: a valid NSImage decoded from our own PNG, set on the main thread.
        unsafe { app.setApplicationIconImage(Some(&image)) };
    }
}

/// The language to use: the one chosen in Settings, else the first of the
/// system's preferred languages that loveletter supports, else English.
fn language_in_effect() -> loveletter_font::Language {
    let preferred: Vec<String> = objc2_foundation::NSLocale::preferredLanguages()
        .iter()
        .map(|l| l.to_string())
        .collect();
    Settings::load()
        .language_in_effect(loveletter_font::Language::first_spoken(&preferred))
        .0
}

/// The menu items that the delegate keeps updating after the bar is built.
struct Menus {
    undo: Retained<NSMenuItem>,
    redo: Retained<NSMenuItem>,
    recent: Retained<NSMenu>,
    stop_kern: Retained<NSMenuItem>,
    join: Retained<NSMenuItem>,
    variation: Retained<NSMenuItem>,
    vertical_text: Retained<NSMenuItem>,
    proportional: Retained<NSMenuItem>,
    one_pen: Retained<NSMenuItem>,
    even_colour: Retained<NSMenuItem>,
    auto_kern_vertical: Retained<NSMenuItem>,
    window: Retained<NSMenu>,
}

/// The last-change line after Undo or Redo. It names the other styles that a
/// family-wide change was undone or redone in too, and those that kept their
/// own version because they changed since (see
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

/// The system's text actions that the Edit menu sends along the responder chain.
fn text_actions() -> [objc2::runtime::Sel; 6] {
    [
        sel!(cut:),
        sel!(copy:),
        sel!(paste:),
        sel!(pasteAsPlainText:),
        sel!(delete:),
        sel!(selectAll:),
    ]
}

thread_local! {
    /// Set while the delegate passes a text action on, so that a text view
    /// that passes it back up its chain to the delegate does not start a loop.
    static PASSING_TEXT_ACTION: Cell<bool> = const { Cell::new(false) };
}

/// Build the menu bar. Returns the items that the delegate keeps updating.
fn install_menu_bar(app: &NSApplication, delegate: &Delegate, mtm: MainThreadMarker) -> Menus {
    let menubar = NSMenu::new(mtm);
    let app_item = NSMenuItem::new(mtm);
    menubar.addItem(&app_item);

    let app_menu = NSMenu::new(mtm);
    // SAFETY: `showAbout:` is implemented by the application delegate, which
    // the responder chain reaches because the item's target is nil.
    let about = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("About Loveletter")),
            Some(sel!(showAbout:)),
            ns_string!(""),
        )
    };
    about.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_ABOUT)));
    app_menu.addItem(&about);
    app_menu.addItem(&NSMenuItem::separatorItem(mtm));
    // SAFETY: `showSettings:` is implemented by the application delegate,
    // which the responder chain reaches because the item's target is nil.
    let settings = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Settings\u{2026}")),
            Some(sel!(showSettings:)),
            ns_string!(","),
        )
    };
    settings.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_SETTINGS)));
    app_menu.addItem(&settings);
    app_menu.addItem(&NSMenuItem::separatorItem(mtm));
    // SAFETY: `quit:` is implemented by the delegate, which the responder
    // chain reaches because the item's target is nil; it ends the sheets
    // and calls `terminate:` itself.
    let quit = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Quit Loveletter")),
            Some(sel!(quit:)),
            ns_string!("q"),
        )
    };
    quit.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_QUIT)));
    app_menu.addItem(&quit);
    app_item.setSubmenu(Some(&app_menu));

    let file_item = NSMenuItem::new(mtm);
    file_item.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_FILE)));
    menubar.addItem(&file_item);
    // Edit and View come next, as the Human Interface Guidelines order the
    // menu bar: the app, File, Edit, View, the app's own menus, Window and
    // Help. Their menus are filled further down.
    let edit_item = NSMenuItem::new(mtm);
    edit_item.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_EDIT)));
    menubar.addItem(&edit_item);
    let view_item = NSMenuItem::new(mtm);
    view_item.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_VIEW)));
    menubar.addItem(&view_item);
    let file_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(tr!("File")));
    // SAFETY: `newFont:` is implemented by the application delegate, which the
    // responder chain reaches because the item's target is nil.
    let new_font = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("New Font\u{2026}")),
            Some(sel!(newFont:)),
            ns_string!("n"),
        )
    };
    new_font.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_NEW_FONT)));
    file_menu.addItem(&new_font);
    // SAFETY: `openFont:` is implemented by the application delegate.
    let open = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Open\u{2026}")),
            Some(sel!(openFont:)),
            ns_string!("o"),
        )
    };
    open.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_OPEN)));
    file_menu.addItem(&open);
    // SAFETY: `showImportFont:` is implemented by the application delegate.
    let import_font = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Import Font\u{2026}")),
            Some(sel!(showImportFont:)),
            ns_string!(""),
        )
    };
    import_font.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_IMPORT_FONT)));
    file_menu.addItem(&import_font);
    // SAFETY: `exportFont:` is implemented by the application delegate.
    let export = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Export\u{2026}")),
            Some(sel!(exportFont:)),
            ns_string!("e"),
        )
    };
    export.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_EXPORT)));
    file_menu.addItem(&export);
    // SAFETY: `exportWebSpecimen:` is implemented by the application delegate.
    let web_specimen = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Export Web Specimen\u{2026}")),
            Some(sel!(exportWebSpecimen:)),
            ns_string!(""),
        )
    };
    web_specimen.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_WEB_SPECIMEN)));
    file_menu.addItem(&web_specimen);
    // SAFETY: `releaseWeb:` is implemented by the application delegate.
    let release_web = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Release for the Web\u{2026}")),
            Some(sel!(releaseWeb:)),
            ns_string!(""),
        )
    };
    release_web.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_RELEASE_WEB)));
    file_menu.addItem(&release_web);
    file_menu.addItem(&NSMenuItem::separatorItem(mtm));
    // SAFETY: `showSamplePhrases:` is implemented by the application delegate.
    let sample_phrases = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Sample Page Phrases\u{2026}")),
            Some(sel!(showSamplePhrases:)),
            ns_string!(""),
        )
    };
    sample_phrases.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_SAMPLE_PHRASES)));
    file_menu.addItem(&sample_phrases);
    // SAFETY: `printSamplePage:` is implemented by the application delegate.
    // Command-P, the standard Print shortcut.
    let print_sample = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Print Sample Page\u{2026}")),
            Some(sel!(printSamplePage:)),
            ns_string!("p"),
        )
    };
    print_sample.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_PRINT_SAMPLE)));
    file_menu.addItem(&print_sample);
    file_menu.addItem(&NSMenuItem::separatorItem(mtm));
    // SAFETY: `showRebuild:` is implemented by the application delegate.
    let rebuild = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Rebuild\u{2026}")),
            Some(sel!(showRebuild:)),
            ns_string!(""),
        )
    };
    rebuild.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_REBUILD)));
    file_menu.addItem(&rebuild);
    let recent_item = NSMenuItem::new(mtm);
    recent_item.setTitle(&NSString::from_str(tr!("Open Recent")));
    recent_item.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_OPEN_RECENT)));
    let recent = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(tr!("Open Recent")));
    recent.setAutoenablesItems(false);
    recent_item.setSubmenu(Some(&recent));
    file_menu.addItem(&recent_item);
    // SAFETY: `importLetters:` is implemented by the application delegate.
    let letters = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Import Letters from a Picture\u{2026}")),
            Some(sel!(importLetters:)),
            ns_string!("i"),
        )
    };
    letters.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_IMPORT_LETTERS)));
    file_menu.addItem(&letters);
    file_item.setSubmenu(Some(&file_menu));

    // Font: what an agent would do, one step per item.
    let font_item = NSMenuItem::new(mtm);
    menubar.addItem(&font_item);
    let font_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(tr!("Font")));
    // SAFETY: both selectors are implemented by the application delegate.
    let apply = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Apply Suggested Style")),
            Some(sel!(applySuggestion:)),
            ns_string!(""),
        )
    };
    apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_APPLY_SUGGESTION)));
    font_menu.addItem(&apply);
    // SAFETY: as above.
    let auto_kern = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Auto Kern")),
            Some(sel!(autoKern:)),
            ns_string!(""),
        )
    };
    auto_kern.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_AUTO_KERN)));
    font_menu.addItem(&auto_kern);
    // SAFETY: as above.
    let auto_kern_words = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Auto Kern from Words")),
            Some(sel!(autoKernWords:)),
            ns_string!(""),
        )
    };
    auto_kern_words
        .setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_AUTO_KERN_WORDS)));
    font_menu.addItem(&auto_kern_words);
    // SAFETY: `autoKernVertical:` is implemented by the application
    // delegate, which offers the item while the font is set vertically,
    // and otherwise explains in its tooltip why it is not offered.
    let auto_kern_vertical = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Auto Kern Vertical")),
            Some(sel!(autoKernVertical:)),
            ns_string!(""),
        )
    };
    auto_kern_vertical
        .setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_AUTO_KERN_VERTICAL)));
    auto_kern_vertical.setToolTip(Some(&NSString::from_str(&ids::auto_kern_vertical_reason())));
    auto_kern_vertical.setEnabled(false);
    font_menu.addItem(&auto_kern_vertical);
    // SAFETY: `stopAutoKern:` is implemented by the application delegate,
    // which also decides when the item is offered (`validateMenuItem:`):
    // while the font has a kerning run, following or waiting.
    let stop_kern = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Stop Auto Kern")),
            Some(sel!(stopAutoKern:)),
            ns_string!(""),
        )
    };
    stop_kern.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_STOP_AUTO_KERN)));
    // Off until a font with a kerning run is open. The delegate keeps it
    // current, so the accessibility tree never shows a stale state.
    stop_kern.setEnabled(false);
    font_menu.addItem(&stop_kern);
    // SAFETY: `showKerningCheck:` is implemented by the application delegate.
    let kerning_check = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Kerning Check\u{2026}")),
            Some(sel!(showKerningCheck:)),
            ns_string!(""),
        )
    };
    kerning_check.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_KERNING_CHECK)));
    font_menu.addItem(&kerning_check);
    // SAFETY: `showKernVoice:` is implemented by the application delegate.
    let kern_voice = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Kerning Voice\u{2026}")),
            Some(sel!(showKernVoice:)),
            ns_string!(""),
        )
    };
    kern_voice.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_KERN_VOICE)));
    font_menu.addItem(&kern_voice);
    // SAFETY: as above.
    let reference_fonts = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Reference Fonts\u{2026}")),
            Some(sel!(showReferenceFonts:)),
            ns_string!(""),
        )
    };
    reference_fonts
        .setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_REFERENCE_FONTS)));
    font_menu.addItem(&reference_fonts);
    // SAFETY: as above.
    let spacing = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Spacing & Kerning\u{2026}")),
            Some(sel!(showSpacing:)),
            ns_string!(""),
        )
    };
    spacing.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_SPACING)));
    font_menu.addItem(&spacing);
    // SAFETY: `spaceFont:` is implemented by the application delegate.
    let space_font = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Space All Glyphs")),
            Some(sel!(spaceFont:)),
            ns_string!(""),
        )
    };
    space_font.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_SPACE_FONT)));
    font_menu.addItem(&space_font);
    // SAFETY: `redrawFont:` is implemented by the application delegate.
    let redraw_font = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Redraw All Glyphs")),
            Some(sel!(redrawFont:)),
            ns_string!(""),
        )
    };
    redraw_font.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_REDRAW_FONT)));
    font_menu.addItem(&redraw_font);
    // SAFETY: as above.
    let briefing = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Copy Agent Briefing")),
            Some(sel!(copyBriefing:)),
            ns_string!(""),
        )
    };
    briefing.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_COPY_BRIEFING)));
    font_menu.addItem(&briefing);
    // SAFETY: as above.
    let masters = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Masters\u{2026}")),
            Some(sel!(showMasters:)),
            ns_string!("m"),
        )
    };
    // Option-Command-M: Command-M alone is Window > Minimize in every Mac app.
    masters.setKeyEquivalentModifierMask(
        objc2_app_kit::NSEventModifierFlags::Option | objc2_app_kit::NSEventModifierFlags::Command,
    );
    masters.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_MASTERS)));
    font_menu.addItem(&masters);
    // SAFETY: as above.
    let compare = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Compare With\u{2026}")),
            Some(sel!(showCompare:)),
            ns_string!(""),
        )
    };
    compare.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_COMPARE)));
    font_menu.addItem(&compare);
    // SAFETY: as above.
    let compare_chars = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Compare Characters\u{2026}")),
            Some(sel!(showCompareChars:)),
            ns_string!(""),
        )
    };
    compare_chars.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_COMPARE_CHARS)));
    font_menu.addItem(&compare_chars);
    // SAFETY: as above. Option-Command-C.
    let compare_text = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Compare Text\u{2026}")),
            Some(sel!(showCompareText:)),
            ns_string!("c"),
        )
    };
    compare_text.setKeyEquivalentModifierMask(
        objc2_app_kit::NSEventModifierFlags::Option | objc2_app_kit::NSEventModifierFlags::Command,
    );
    compare_text.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_COMPARE_TEXT)));
    font_menu.addItem(&compare_text);
    // SAFETY: `showBlindReading:` is implemented by the application delegate.
    let blind_reading = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Blind Reading\u{2026}")),
            Some(sel!(showBlindReading:)),
            ns_string!(""),
        )
    };
    blind_reading.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_BLIND_READING)));
    font_menu.addItem(&blind_reading);
    // SAFETY: as above. "K" is Shift-Command-K.
    let check = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Check\u{2026}")),
            Some(sel!(showCheck:)),
            ns_string!("K"),
        )
    };
    check.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_CHECK)));
    font_menu.addItem(&check);
    // SAFETY: as above. Option-Command-P.
    let proof = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Proof\u{2026}")),
            Some(sel!(showProof:)),
            ns_string!("p"),
        )
    };
    proof.setKeyEquivalentModifierMask(
        objc2_app_kit::NSEventModifierFlags::Option | objc2_app_kit::NSEventModifierFlags::Command,
    );
    proof.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_PROOF)));
    font_menu.addItem(&proof);
    // SAFETY: as above.
    let metrics = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Metrics\u{2026}")),
            Some(sel!(showMetrics:)),
            ns_string!(""),
        )
    };
    metrics.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_METRICS)));
    font_menu.addItem(&metrics);
    // SAFETY: as above.
    let rename = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Names and Licence\u{2026}")),
            Some(sel!(showRename:)),
            ns_string!(""),
        )
    };
    rename.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_RENAME)));
    font_menu.addItem(&rename);
    // SAFETY: as above.
    let add_style = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Add Style\u{2026}")),
            Some(sel!(showAddStyle:)),
            ns_string!(""),
        )
    };
    add_style.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_ADD_STYLE)));
    font_menu.addItem(&add_style);
    // SAFETY: as above.
    let remove_style = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Remove Style\u{2026}")),
            Some(sel!(removeStyle:)),
            ns_string!(""),
        )
    };
    remove_style.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_REMOVE_STYLE)));
    font_menu.addItem(&remove_style);
    // SAFETY: as above.
    let compose = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Compose Ligatures\u{2026}")),
            Some(sel!(showCompose:)),
            ns_string!(""),
        )
    };
    compose.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_COMPOSE_LIGATURES)));
    font_menu.addItem(&compose);
    // SAFETY: as above.
    let add_features = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Add Standard Features\u{2026}")),
            Some(sel!(showAddFeatures:)),
            ns_string!(""),
        )
    };
    add_features.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_ADD_FEATURES)));
    font_menu.addItem(&add_features);
    // SAFETY: as above.
    let marks = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Marks\u{2026}")),
            Some(sel!(showMarks:)),
            ns_string!(""),
        )
    };
    marks.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_FONT_MARKS)));
    font_menu.addItem(&marks);
    // SAFETY: as above.
    let kerning_groups = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Kerning Groups\u{2026}")),
            Some(sel!(showKerningGroups:)),
            ns_string!(""),
        )
    };
    kerning_groups.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_KERNING_GROUPS)));
    font_menu.addItem(&kerning_groups);
    // SAFETY: `showKerningPairs:` is implemented by the application delegate.
    let kerning_pairs = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Kerning Pairs\u{2026}")),
            Some(sel!(showKerningPairs:)),
            ns_string!(""),
        )
    };
    kerning_pairs.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_KERNING_PAIRS)));
    font_menu.addItem(&kerning_pairs);
    // SAFETY: as above.
    let monospace = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Monospace\u{2026}")),
            Some(sel!(showMonospace:)),
            ns_string!(""),
        )
    };
    monospace.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_MONOSPACE)));
    font_menu.addItem(&monospace);
    // SAFETY: as above.
    let overshoot = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Overshoot and Ink Traps\u{2026}")),
            Some(sel!(showOvershoot:)),
            ns_string!(""),
        )
    };
    overshoot.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_OVERSHOOT)));
    font_menu.addItem(&overshoot);
    // SAFETY: `joinLetters:` is implemented by the application delegate,
    // which keeps the item's check mark on the font's state.
    let join = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Join Letters")),
            Some(sel!(joinLetters:)),
            ns_string!(""),
        )
    };
    join.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_JOIN_LETTERS)));
    font_menu.addItem(&join);
    // SAFETY: `naturalVariation:` is implemented by the application
    // delegate, which keeps the item's check mark on the font's state.
    let variation = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Natural Variation")),
            Some(sel!(naturalVariation:)),
            ns_string!(""),
        )
    };
    variation.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_NATURAL_VARIATION)));
    font_menu.addItem(&variation);
    // SAFETY: `verticalText:` and `proportionalAdvances:` are implemented
    // by the application delegate, which keeps each item's check mark on
    // the font's state.
    let vertical_text = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Vertical Text")),
            Some(sel!(verticalText:)),
            ns_string!(""),
        )
    };
    vertical_text.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_VERTICAL_TEXT)));
    font_menu.addItem(&vertical_text);
    // SAFETY: as above.
    let proportional = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Proportional Advances")),
            Some(sel!(proportionalAdvances:)),
            ns_string!(""),
        )
    };
    proportional.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_PROPORTIONAL)));
    font_menu.addItem(&proportional);
    // SAFETY: `showJoinCheck:` is implemented by the application delegate.
    let join_check = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Join Check\u{2026}")),
            Some(sel!(showJoinCheck:)),
            ns_string!(""),
        )
    };
    join_check.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_JOIN_CHECK)));
    font_menu.addItem(&join_check);
    // SAFETY: `showHintCheck:` is implemented by the application delegate.
    let hint_check = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Hinting Check\u{2026}")),
            Some(sel!(showHintCheck:)),
            ns_string!(""),
        )
    };
    hint_check.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_HINT_CHECK)));
    font_menu.addItem(&hint_check);
    // SAFETY: as above.
    let add_template = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Add Glyphs from Template\u{2026}")),
            Some(sel!(showAddTemplate:)),
            ns_string!(""),
        )
    };
    add_template.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_ADD_TEMPLATE)));
    font_menu.addItem(&add_template);
    // SAFETY: as above.
    let link_lookalikes = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Link Look-alikes")),
            Some(sel!(linkLookalikes:)),
            ns_string!(""),
        )
    };
    link_lookalikes
        .setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_LINK_LOOKALIKES)));
    font_menu.addItem(&link_lookalikes);
    // SAFETY: `onePen:` is implemented by the application delegate, which
    // keeps the item's check mark on the font's weight policy.
    let one_pen = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("One Pen for Ideographs")),
            Some(sel!(onePen:)),
            ns_string!(""),
        )
    };
    one_pen.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_ONE_PEN)));
    font_menu.addItem(&one_pen);
    // SAFETY: `evenColour:` is implemented by the application delegate.
    let even_colour = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Even the Colour")),
            Some(sel!(evenColour:)),
            ns_string!(""),
        )
    };
    even_colour.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_EVEN_COLOUR)));
    font_menu.addItem(&even_colour);
    // SAFETY: `evenLetters:` is implemented by the application delegate.
    let even_letters = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Even the Letters")),
            Some(sel!(evenLetters:)),
            ns_string!(""),
        )
    };
    even_letters.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_EVEN_LETTERS)));
    font_menu.addItem(&even_letters);
    // SAFETY: `balanceSet:` is implemented by the application delegate.
    let balance = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Balance the Set")),
            Some(sel!(balanceSet:)),
            ns_string!(""),
        )
    };
    balance.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_BALANCE)));
    font_menu.addItem(&balance);
    // SAFETY: `showComposeHan:` is implemented by the application delegate.
    let compose_han = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Compose Han\u{2026}")),
            Some(sel!(showComposeHan:)),
            ns_string!(""),
        )
    };
    compose_han.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_COMPOSE_HAN)));
    font_menu.addItem(&compose_han);
    // SAFETY: `composeStale:` is implemented by the application delegate.
    let compose_stale = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Lay Out Stale Han Characters")),
            Some(sel!(composeStale:)),
            ns_string!(""),
        )
    };
    compose_stale.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_COMPOSE_STALE)));
    compose_stale.setToolTip(Some(&NSString::from_str(tr!(
        "Lay out again, from the structures that they keep, the composed Han characters that an older layout rule laid out"
    ))));
    font_menu.addItem(&compose_stale);
    // SAFETY: `showPenAdvice:` is implemented by the application delegate.
    let pen_advice = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Pen Advice\u{2026}")),
            Some(sel!(showPenAdvice:)),
            ns_string!(""),
        )
    };
    pen_advice.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_PEN_ADVICE)));
    font_menu.addItem(&pen_advice);
    // SAFETY: as above.
    let add_code_ligatures = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Add Code Ligatures")),
            Some(sel!(addCodeLigatures:)),
            ns_string!(""),
        )
    };
    add_code_ligatures
        .setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_ADD_CODE_LIGATURES)));
    font_menu.addItem(&add_code_ligatures);
    // The commands that have no control of their own, in one sheet.
    font_menu.addItem(&NSMenuItem::separatorItem(mtm));
    // SAFETY: `showMoreCommands:` is implemented by the application delegate.
    let more_commands = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("More Commands\u{2026}")),
            Some(sel!(showMoreCommands:)),
            ns_string!(""),
        )
    };
    more_commands.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_MORE_COMMANDS)));
    font_menu.addItem(&more_commands);
    font_item.setSubmenu(Some(&font_menu));

    // Glyph: the lifecycle operations that the CLI owns, on the field's glyph.
    let glyph_item = NSMenuItem::new(mtm);
    glyph_item.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_GLYPH)));
    menubar.addItem(&glyph_item);
    let glyph_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(tr!("Glyph")));
    let glyph = |title: &str, action: objc2::runtime::Sel, id: &str| -> Retained<NSMenuItem> {
        // SAFETY: the selector is implemented by the delegate, which the
        // responder chain reaches because the item's target is nil.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                ns_string!(""),
            )
        };
        item.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        item
    };
    glyph_menu.addItem(&glyph(
        tr!("New Glyph\u{2026}"),
        sel!(newGlyph:),
        ids::MENU_GLYPH_NEW,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Delete Glyph"),
        sel!(deleteGlyph:),
        ids::MENU_GLYPH_DELETE,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Derive Glyph"),
        sel!(deriveGlyph:),
        ids::MENU_GLYPH_DERIVE,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Derive All Glyphs"),
        sel!(deriveAllGlyphs:),
        ids::MENU_GLYPH_DERIVE_ALL,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Redraw Ligature"),
        sel!(redrawLigature:),
        ids::MENU_GLYPH_REDRAW_LIGATURE,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Advance\u{2026}"),
        sel!(showAdvance:),
        ids::MENU_GLYPH_ADVANCE,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Sidebearings\u{2026}"),
        sel!(showSidebearings:),
        ids::MENU_GLYPH_SIDEBEARINGS,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Transform\u{2026}"),
        sel!(showTransform:),
        ids::MENU_GLYPH_TRANSFORM,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Aperture\u{2026}"),
        sel!(showAperture:),
        ids::MENU_GLYPH_APERTURE,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Marks in Glyph\u{2026}"),
        sel!(showPlacements:),
        ids::MENU_GLYPH_MARKS,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Parts in Glyph\u{2026}"),
        sel!(showParts:),
        ids::MENU_GLYPH_PARTS,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Compose from Structure\u{2026}"),
        sel!(showStructure:),
        ids::MENU_GLYPH_STRUCTURE,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Draw Left Form"),
        sel!(drawLeftForm:),
        ids::MENU_GLYPH_LEFT_FORM,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Draw Wide Form"),
        sel!(drawWideForm:),
        ids::MENU_GLYPH_WIDE_FORM,
    ));
    let add_flourish = glyph(
        tr!("Add Flourish"),
        sel!(addFlourish:),
        ids::MENU_GLYPH_FLOURISH,
    );
    add_flourish.setToolTip(Some(&NSString::from_str(tr!(
        "Give the glyph the flourish that fits it: a canopy over a capital, a sweep under a descender, a longer crossbar"
    ))));
    glyph_menu.addItem(&add_flourish);
    let remove_flourish = glyph(
        tr!("Remove Flourish"),
        sel!(removeFlourish:),
        ids::MENU_GLYPH_REMOVE_FLOURISH,
    );
    remove_flourish.setToolTip(Some(&NSString::from_str(tr!(
        "Take the flourish off the glyph, so that it is drawn as it was before"
    ))));
    glyph_menu.addItem(&remove_flourish);
    let clear_corrections = glyph(
        tr!("Clear Outline Corrections"),
        sel!(clearOutlineCorrections:),
        ids::MENU_GLYPH_CLEAR_CORRECTIONS,
    );
    clear_corrections.setToolTip(Some(&NSString::from_str(tr!(
        "Take away every correction of the glyph's outline, so that its strokes alone draw it"
    ))));
    glyph_menu.addItem(&clear_corrections);
    let absorb = glyph(
        tr!("Absorb Outline Overrides"),
        sel!(absorbOutlineOverrides:),
        ids::MENU_GLYPH_ABSORB,
    );
    absorb.setToolTip(Some(&NSString::from_str(tr!(
        "Move the skeleton to draw what the corrections draw, and keep as corrections only what it cannot draw"
    ))));
    glyph_menu.addItem(&absorb);
    let fit = glyph(
        tr!("Fit Skeleton to Outline"),
        sel!(fitSkeletonToOutline:),
        ids::MENU_GLYPH_FIT_SKELETON,
    );
    fit.setToolTip(Some(&NSString::from_str(tr!(
        "Find the skeleton that draws the glyph's baked outline"
    ))));
    glyph_menu.addItem(&fit);
    // Option-Command-N: a note is how a person steers the agent.
    let notes = glyph(tr!("Notes\u{2026}"), sel!(showNotes:), ids::MENU_NOTES);
    notes.setKeyEquivalent(ns_string!("n"));
    notes.setKeyEquivalentModifierMask(
        objc2_app_kit::NSEventModifierFlags::Option | objc2_app_kit::NSEventModifierFlags::Command,
    );
    glyph_menu.addItem(&notes);
    glyph_menu.addItem(&glyph(
        tr!("Unicode\u{2026}"),
        sel!(showUnicodes:),
        ids::MENU_GLYPH_UNICODES,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Anchors\u{2026}"),
        sel!(showAnchors:),
        ids::MENU_GLYPH_ANCHORS,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Shaping\u{2026}"),
        sel!(showShaping:),
        ids::MENU_GLYPH_SHAPING,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Reordering\u{2026}"),
        sel!(showReordering:),
        ids::MENU_GLYPH_REORDERING,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Make Alternate\u{2026}"),
        sel!(showAlternate:),
        ids::MENU_GLYPH_ALTERNATE,
    ));
    glyph_menu.addItem(&glyph(
        tr!("Copy From Font\u{2026}"),
        sel!(showCopy:),
        ids::MENU_GLYPH_COPY,
    ));
    glyph_item.setSubmenu(Some(&glyph_menu));

    // Kern: pairs and groups, one step each.
    let kern_item = NSMenuItem::new(mtm);
    kern_item.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_KERN)));
    menubar.addItem(&kern_item);
    let kern_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(tr!("Kern")));
    // SAFETY: the selector is implemented by the application delegate, which
    // the responder chain reaches because the item's target is nil.
    let kern_set = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Set Pair\u{2026}")),
            Some(sel!(showKernSet:)),
            ns_string!(""),
        )
    };
    kern_set.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_KERN_SET)));
    kern_menu.addItem(&kern_set);
    kern_item.setSubmenu(Some(&kern_menu));

    // Window: the standard items of a Mac app, and AppKit fills the rest of
    // the menu with the windows that are open, as the guidelines ask. They
    // act on the key window through the responder chain.
    let window_item = NSMenuItem::new(mtm);
    window_item.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_WINDOW)));
    menubar.addItem(&window_item);
    let window_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(tr!("Window")));
    // SAFETY: `performMiniaturize:` is NSWindow's own action; AppKit sends it
    // to the key window through the responder chain.
    let minimize = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Minimize")),
            Some(sel!(performMiniaturize:)),
            ns_string!("m"),
        )
    };
    minimize.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_WINDOW_MINIMIZE)));
    window_menu.addItem(&minimize);
    // SAFETY: `performZoom:` is NSWindow's own action, sent the same way.
    let zoom = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Zoom")),
            Some(sel!(performZoom:)),
            ns_string!(""),
        )
    };
    zoom.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_WINDOW_ZOOM)));
    window_menu.addItem(&zoom);
    window_menu.addItem(&NSMenuItem::separatorItem(mtm));
    // SAFETY: `arrangeInFront:` is NSApplication's own action.
    let front = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Bring All to Front")),
            Some(sel!(arrangeInFront:)),
            ns_string!(""),
        )
    };
    front.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_WINDOW_FRONT)));
    window_menu.addItem(&front);
    window_item.setSubmenu(Some(&window_menu));
    // The menu is handed back, not set here: becoming the application's
    // windows menu before the main window exists keeps that window out of
    // the accessibility tree (backlog item 250), so the caller sets it once
    // the window is there.

    // Edit: Undo and Redo walk the font's history, unless a text field that
    // is being typed in has typing of its own to undo (see
    // `typing_undo_manager`). They target the delegate, which names the
    // change and enables them. Cut, Copy, Paste, Paste and Match Style,
    // Delete and Select All are the system's own. They go along the responder
    // chain to whatever text is being typed in, and that text enables them.
    let edit_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(tr!("Edit")));
    // SAFETY: both selectors are implemented by the delegate, which outlives the menu.
    let undo = unsafe {
        let item = NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Undo")),
            Some(sel!(undoChange:)),
            ns_string!("z"),
        );
        item.setTarget(Some(delegate));
        item
    };
    undo.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_UNDO)));
    undo.setEnabled(false);
    // SAFETY: as above.
    let redo = unsafe {
        let item = NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Redo")),
            Some(sel!(redoChange:)),
            ns_string!("Z"),
        );
        item.setTarget(Some(delegate));
        item
    };
    redo.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_REDO)));
    redo.setEnabled(false);
    edit_menu.addItem(&undo);
    edit_menu.addItem(&redo);
    // SAFETY: as above.
    let history = unsafe {
        let item = NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("History\u{2026}")),
            Some(sel!(showHistory:)),
            ns_string!("y"),
        );
        item.setTarget(Some(delegate));
        item
    };
    history.setAccessibilityIdentifier(Some(&NSString::from_str(ids::MENU_HISTORY)));
    edit_menu.addItem(&history);
    edit_menu.addItem(&NSMenuItem::separatorItem(mtm));
    let option_shift = objc2_app_kit::NSEventModifierFlags::Option
        | objc2_app_kit::NSEventModifierFlags::Shift
        | objc2_app_kit::NSEventModifierFlags::Command;
    for (title, action, key, modifiers, id) in [
        (tr!("Cut"), sel!(cut:), "x", None, ids::MENU_CUT),
        (tr!("Copy"), sel!(copy:), "c", None, ids::MENU_COPY),
        (tr!("Paste"), sel!(paste:), "v", None, ids::MENU_PASTE),
        (
            tr!("Paste and Match Style"),
            sel!(pasteAsPlainText:),
            "v",
            Some(option_shift),
            ids::MENU_PASTE_MATCH_STYLE,
        ),
        (tr!("Delete"), sel!(delete:), "", None, ids::MENU_DELETE),
        (
            tr!("Select All"),
            sel!(selectAll:),
            "a",
            None,
            ids::MENU_SELECT_ALL,
        ),
    ] {
        // SAFETY: a standard text action with a nil target: AppKit sends it
        // along the responder chain to the text being typed in, and to the
        // delegate (which implements each one) when nothing else takes it.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        };
        if let Some(modifiers) = modifiers {
            item.setKeyEquivalentModifierMask(modifiers);
        }
        item.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        edit_menu.addItem(&item);
    }
    edit_item.setSubmenu(Some(&edit_menu));

    // View: how the editor shows the glyph.
    let view_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(tr!("View")));
    // SAFETY: `toggleNeighbours:` is implemented by the application
    // delegate, which the responder chain reaches because the item's target
    // is nil; validation ticks it and enables it while an editor is open.
    let neighbours = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Show Neighbours")),
            Some(sel!(toggleNeighbours:)),
            ns_string!("N"),
        )
    };
    neighbours.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_SHOW_NEIGHBOURS)));
    neighbours.setToolTip(Some(&NSString::from_str(tr!(
        "Show the glyph between context letters (\u{21E7}\u{2318}N)"
    ))));
    view_menu.addItem(&neighbours);
    // SAFETY: `toggleOutlinePoints:` is implemented by the application
    // delegate, which the responder chain reaches because the item's target
    // is nil; validation ticks it and enables it while the editor shows a
    // glyph that strokes draw.
    let outline_points = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(tr!("Show Outline Points")),
            Some(sel!(toggleOutlinePoints:)),
            ns_string!("O"),
        )
    };
    outline_points
        .setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_SHOW_OUTLINE_POINTS)));
    outline_points.setToolTip(Some(&NSString::from_str(tr!(
        "Show the points of the drawn outline beside the skeleton's handles, to drag them or move them with the arrow keys (\u{21E7}\u{2318}O)"
    ))));
    view_menu.addItem(&outline_points);
    view_item.setSubmenu(Some(&view_menu));

    app.setMainMenu(Some(&menubar));
    Menus {
        undo,
        redo,
        recent,
        stop_kern,
        join,
        variation,
        vertical_text,
        proportional,
        one_pen,
        even_colour,
        auto_kern_vertical,
        window: window_menu,
    }
}

pub fn run() {
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("Loveletter must start on the main thread.");
        std::process::exit(2);
    };
    let app = NSApplication::sharedApplication(mtm);
    let delegate = Delegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // An edit waits a while for an agent's save, and the status line shows the wait.
    loveletter_font::session::set_edit_wait(loveletter_font::session::APP_EDIT_WAIT);
    WAIT_SHOWN.with(|w| w.borrow_mut().delegate = Some(Weak::from_retained(&delegate)));
    app.run();
}

/// The distance table the Compare sheet shows: what `font distance
/// --against <reference>` prints, with the target's weights, one axis per
/// line and the total last.
fn distance_table(
    font: &loveletter_font::Font,
    reference: &std::path::Path,
) -> loveletter_font::Result<String> {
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

/// Font > Pen Advice… and File > Rebuild…: the sheets over `font pen
/// advice` and `font rebuild`. Their work runs off the main thread, and
/// their Apply is one undo step.
impl Delegate {
    /// Font > Pen Advice…, or the button beside the editor's pen: the sheet,
    /// over the editor when it was opened from there. It reads the pen from
    /// the font's loops and joins off the main thread.
    fn show_pen_advice(&self, from_editor: bool) {
        if self.ivars().pen_advice.borrow().is_some() {
            return;
        }
        self.reload_now();
        let font = loveletter_font::timing::timed("pen advice: copy the open font", || {
            self.ivars()
                .session
                .borrow()
                .as_ref()
                .map(|s| s.font().clone())
        });
        let Some(font) = font else {
            self.set_status(tr!("Open or create a font to ask about its pen."));
            return;
        };
        let editor = from_editor
            .then(|| {
                self.ivars()
                    .editor
                    .borrow()
                    .as_ref()
                    .map(|e| e.window.clone())
            })
            .flatten();
        let Some(parent) = editor.or_else(|| self.ivars().window.get().cloned()) else {
            return;
        };
        let sheet = crate::pen_advice::PenAdviceSheet::new(self.mtm(), self);
        begin_sheet(&parent, &sheet.window);
        sheet.read(self.mtm(), self, font);
        *self.ivars().pen_advice.borrow_mut() = Some(sheet);
    }

    fn close_pen_advice(&self) {
        let Some(sheet) = self.ivars().pen_advice.borrow_mut().take() else {
            return;
        };
        sheet.cancel();
        if let Some(parent) = sheet.window.sheetParent() {
            parent.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// The tick: show the advice, once it is read.
    fn poll_pen_advice(&self) {
        let sheet = self.ivars().pen_advice.borrow().clone();
        if let Some(sheet) = sheet {
            sheet.poll(self.mtm(), self);
        }
    }

    /// Apply: set the chosen pen the way its command sets it, as one change.
    /// A new pen draws every letter again and kerns again whatever follows
    /// the shapes, which takes seconds on a whole font. So a session of its
    /// own writes it off the main thread, while the sheet reports this. The
    /// window follows the write as it follows any other, and the sheet
    /// closes once the write is in.
    fn apply_pen_advice(&self) {
        if self.ivars().pen_task.borrow().is_some() {
            return;
        }
        let Some(sheet) = self.ivars().pen_advice.borrow().clone() else {
            return;
        };
        let Some(candidate) = sheet.chosen() else {
            return;
        };
        let Some(place) = self.ivars().session.borrow().as_ref().map(|s| s.place()) else {
            return;
        };
        sheet.show_writing();
        let op = candidate.op;
        let task = WriteTask::start(place.path().to_path_buf(), move |commit, _| {
            place.execute(op, commit)
        });
        *self.ivars().pen_task.borrow_mut() = Some(task);
    }

    /// The tick: once the pen that Apply wrote is taken in, close the sheet
    /// and report what else the change did (the family, the kerning). For a
    /// write that failed, the sheet shows why and offers Apply again.
    fn poll_pen_write(&self) {
        let Some(end) = self.poll_write(&self.ivars().pen_task) else {
            return;
        };
        match end {
            WriteEnd::Written(worked) => {
                self.close_pen_advice();
                if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
                    session.record_carry(worked.carry, worked.only);
                }
                self.show_carry();
                self.show_rekerned(worked.extra.pairs, worked.extra.waited);
                // A pen that differs from the template's: the review to run,
                // as the CLI reports it beside the change.
                let off = self
                    .ivars()
                    .session
                    .borrow()
                    .as_ref()
                    .and_then(|s| ids::pen_off_template_line(s.font()));
                if let Some(line) = off {
                    self.set_status(&line);
                }
            }
            WriteEnd::Failed(e) => {
                if let Some(sheet) = self.ivars().pen_advice.borrow().as_ref() {
                    sheet.show_error(&plain_error(tr!("Could not set the pen"), &e));
                }
            }
            WriteEnd::Elsewhere(font) => {
                self.set_status(&ids::written_elsewhere_line(&font_label(&font)))
            }
            WriteEnd::Unchanged(_) | WriteEnd::Stopped => self.close_pen_advice(),
        }
        self.after_write();
    }

    /// File > Rebuild…: the sheet, set to rebuild onto the font's own
    /// template from its first change, with the dry run worked out at once.
    fn show_rebuild(&self) {
        if self.ivars().rebuild.borrow().is_some() {
            return;
        }
        self.reload_now();
        // The history is read off the main thread, because reading it whole
        // takes seconds on a font of a thousand changes. From is filled once
        // the history arrives.
        let made = self.ivars().session.borrow().as_ref().map(|session| {
            (
                crate::rebuild::templates_for(&session.font().template),
                session.place(),
            )
        });
        let Some((templates, place)) = made else {
            self.set_status(tr!("Open or create a font to rebuild it."));
            return;
        };
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        let sheet = crate::rebuild::RebuildSheet::new(self.mtm(), self, &templates, &[]);
        sheet.read_recipe(place);
        begin_sheet(window, &sheet.window);
        *self.ivars().rebuild.borrow_mut() = Some(sheet);
        self.follow_rebuild();
    }

    /// The tick, or a choice of Onto or From: the dry run follows the choices.
    fn follow_rebuild(&self) {
        let Some(sheet) = self.ivars().rebuild.borrow().clone() else {
            return;
        };
        sheet.follow(self.mtm(), || {
            self.ivars().session.borrow().as_ref().map(|s| s.place())
        });
    }

    /// Cancel: the sheet closes and nothing has changed.
    fn close_rebuild(&self) {
        let Some(sheet) = self.ivars().rebuild.borrow_mut().take() else {
            return;
        };
        sheet.stop();
        if let Some(window) = self.ivars().window.get() {
            window.endSheet(&sheet.window);
        }
        sheet.window.orderOut(None);
    }

    /// Choose…: the platform's open panel fills the other font's path.
    fn choose_rebuild_font(&self) {
        let Some(sheet) = self.ivars().rebuild.borrow().clone() else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(true);
        panel.setPrompt(Some(&NSString::from_str(tr!("Choose"))));
        panel.setMessage(Some(&NSString::from_str(tr!(
            "Choose the font to rebuild onto"
        ))));
        if panel.runModal() == NSModalResponseOK
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            sheet.set_font_path(std::path::Path::new(&path.to_string()));
            self.follow_rebuild();
        }
    }

    /// Apply: the listed plan, written as one change in the font that it
    /// applies to, as `font rebuild` without `--dry-run` writes it. For a font
    /// that moved on since the plan was worked out, the plan is worked out again.
    /// Apply: the dry run, written as one change off the main thread by a
    /// session of its own, because a rebuild draws every glyph again, which
    /// takes seconds on a whole font. Meanwhile the sheet reports this and
    /// the window keeps responding. The window follows the write as it
    /// follows any other, and the sheet closes once the write is in. A font
    /// that moved on since the dry run is planned again instead, so Apply
    /// never writes a plan made for another font.
    fn apply_rebuild(&self) {
        let Some(sheet) = self.ivars().rebuild.borrow().clone() else {
            return;
        };
        let Some(planned) = sheet.planned() else {
            return;
        };
        if sheet.writing() {
            return;
        }
        sheet.show_writing();
        let glyphs = planned.rebuilt.glyphs.len();
        self.edit_off_main_thread(
            move |session| {
                let source: &mut loveletter_font::Session<loveletter_format::UfoStore> = session;
                if crate::rebuild::applied_ids(&*source)? != planned.seen {
                    return Ok(None);
                }
                match &planned.onto {
                    crate::rebuild::Onto::Template(name) => {
                        loveletter_font::rebuild::write(
                            source,
                            &planned.rebuilt,
                            &loveletter_font::rebuild::label(name, None),
                        )?;
                        Ok(Some(name.clone()))
                    }
                    crate::rebuild::Onto::Font(path) => {
                        let mut target = crate::rebuild::open_target(&*source, path)?;
                        let label =
                            loveletter_font::rebuild::label(path, Some(&source.font().info.family));
                        loveletter_font::rebuild::write(&mut target, &planned.rebuilt, &label)?;
                        Ok(Some(path.clone()))
                    }
                }
            },
            move |this, outcome| {
                sheet.show_written();
                match outcome {
                    Ok(Some(onto)) => {
                        this.close_rebuild();
                        this.set_last_change(&ids::rebuilt_line(&onto, glyphs));
                        this.refresh();
                    }
                    Ok(None) => sheet.plan_again(),
                    Err(e) => sheet.show_error(&plain_error(tr!("Could not rebuild the font"), &e)),
                }
            },
        );
    }
}

/// Present `sheet` on `parent`. Under a blackbox test the sheet is made
/// transparent first, like every other window that the app opens then. A
/// test drives it through the accessibility tree, and a person at the
/// keyboard never sees it.
pub fn begin_sheet(parent: &NSWindow, sheet: &NSWindow) {
    if std::env::var("LOVELETTER_UI_TEST").is_ok() {
        sheet.setAlphaValue(0.0);
    }
    sheet_takes_keyboard_under_test(parent);
    parent.beginSheet_completionHandler(sheet, None);
    hand_back_focus_under_test(parent.mtm());
}

/// Under a blackbox test, a sheet (or an alert) on `parent` takes the
/// keyboard of its window, as it does for a person. The driver's keys go
/// to the sheet (see `keyboard_window_under_test`).
pub fn sheet_takes_keyboard_under_test(parent: &NSWindow) {
    if std::env::var("LOVELETTER_UI_TEST").is_ok() {
        KEYBOARD_WINDOW.with(|w| *w.borrow_mut() = Some(parent.retain()));
    }
}

thread_local! {
    /// Under a blackbox test, the window the app last made key.
    static KEYBOARD_WINDOW: std::cell::RefCell<Option<Retained<NSWindow>>> =
        const { std::cell::RefCell::new(None) };
}

/// Make `window` key and bring it forward among the app's windows, as a
/// click on it does. Under a blackbox test the app is never in front, so
/// AppKit neither makes the window key nor reorders it. The window is
/// remembered instead, and the driver's keys go to it (see
/// `keyboard_window_under_test`).
pub fn give_keyboard(window: &NSWindow) {
    window.makeKeyAndOrderFront(None);
    if std::env::var("LOVELETTER_UI_TEST").is_ok() {
        KEYBOARD_WINDOW.with(|w| *w.borrow_mut() = Some(window.retain()));
    }
}

/// Under a blackbox test, give the keyboard straight back to whatever the
/// person was typing in. Opening a window or a sheet brings the app forward,
/// and waiting for the next tick would let a few keystrokes land in the test.
pub fn hand_back_focus_under_test(mtm: MainThreadMarker) {
    if std::env::var("LOVELETTER_UI_TEST").is_ok() {
        let app = NSApplication::sharedApplication(mtm);
        if app.isActive() {
            app.deactivate();
        }
    }
}

/// Under a blackbox test, drop every key event that the driver did not post,
/// and deliver the driver's own keys without the app ever being in front.
/// The driver posts its keys to the process and stamps them
/// (`ids::DRIVER_KEY_STAMP`). So the app tells a person typing elsewhere
/// apart exactly, and that person never types into the test.
fn accept_only_driver_keys_under_test() {
    if std::env::var("LOVELETTER_UI_TEST").is_err() {
        return;
    }
    let mask = objc2_app_kit::NSEventMask::KeyDown
        | objc2_app_kit::NSEventMask::KeyUp
        | objc2_app_kit::NSEventMask::FlagsChanged;
    let filter = block2::RcBlock::new(|event: std::ptr::NonNull<objc2_app_kit::NSEvent>| {
        // SAFETY: AppKit hands the monitor a valid event for this call.
        let ns_event = unsafe { event.as_ref() };
        let stamped = ns_event.CGEvent().is_some_and(|cg| {
            objc2_core_graphics::CGEvent::integer_value_field(
                Some(&cg),
                objc2_core_graphics::CGEventField::EventSourceUserData,
            ) == ids::DRIVER_KEY_STAMP
        });
        if !stamped {
            return std::ptr::null_mut();
        }
        match MainThreadMarker::new().and_then(keyboard_window_under_test) {
            Some(window) => {
                deliver_key(&window, ns_event);
                std::ptr::null_mut()
            }
            None => event.as_ptr(),
        }
    });
    // SAFETY: the block returns the event it was given or null, as the
    // monitor requires. The monitor lives as long as the app, so the token
    // it returns is deliberately not kept for removal.
    let _ = unsafe {
        objc2_app_kit::NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &filter)
    };
}

thread_local! {
    /// Under a blackbox test, the view that the driver's drag pressed, which
    /// takes the rest of the drag, as AppKit gives a drag to the view that
    /// took the press.
    static DRAG_VIEW: std::cell::RefCell<Option<Retained<objc2_app_kit::NSView>>> =
        const { std::cell::RefCell::new(None) };
}

/// Under a blackbox test, accept the driver's drags. The driver posts mouse
/// events to the process, as it posts keys, so the app never comes to the
/// front. AppKit would give the press of an app in the back to its window,
/// which only brings itself forward. So the app hands each stamped event to
/// the view under the pointer itself: the press to the view that it lands
/// on, the moves and the release to that same view. Other mouse events pass
/// as usual.
fn accept_driver_drags_under_test() {
    if std::env::var("LOVELETTER_UI_TEST").is_err() {
        return;
    }
    let mask = objc2_app_kit::NSEventMask::LeftMouseDown
        | objc2_app_kit::NSEventMask::LeftMouseDragged
        | objc2_app_kit::NSEventMask::LeftMouseUp;
    let filter = block2::RcBlock::new(|event: std::ptr::NonNull<objc2_app_kit::NSEvent>| {
        // SAFETY: AppKit hands the monitor a valid event for this call.
        let ns_event = unsafe { event.as_ref() };
        let Some(cg) = ns_event.CGEvent() else {
            return event.as_ptr();
        };
        let stamped = objc2_core_graphics::CGEvent::integer_value_field(
            Some(&cg),
            objc2_core_graphics::CGEventField::EventSourceUserData,
        ) == ids::DRIVER_KEY_STAMP;
        if !stamped {
            return event.as_ptr();
        }
        // AppKit's screen points run up from the bottom of the main screen.
        let at = objc2_core_graphics::CGEvent::unflipped_location(Some(&cg));
        if let Some(mtm) = MainThreadMarker::new() {
            deliver_drag(mtm, ns_event, NSPoint::new(at.x, at.y));
        }
        std::ptr::null_mut()
    });
    // SAFETY: the block returns the event it was given or null, as the
    // monitor requires. The monitor lives as long as the app, so the token
    // it returns is deliberately not kept for removal.
    let _ = unsafe {
        objc2_app_kit::NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &filter)
    };
}

/// Give one event of a driver's drag, at `on_screen`, to the view that it
/// belongs to: on the press, the view under the pointer in the window that
/// the app last gave the keyboard to, or else in its front window there.
fn deliver_drag(mtm: MainThreadMarker, event: &objc2_app_kit::NSEvent, on_screen: NSPoint) {
    use objc2_app_kit::NSEventType;
    let kind = event.r#type();
    let view = if kind == NSEventType::LeftMouseDown {
        let app = NSApplication::sharedApplication(mtm);
        let holds = |w: &NSWindow| {
            let f = w.frame();
            w.isVisible()
                && on_screen.x >= f.origin.x
                && on_screen.x <= f.origin.x + f.size.width
                && on_screen.y >= f.origin.y
                && on_screen.y <= f.origin.y + f.size.height
        };
        let asked = KEYBOARD_WINDOW
            .with(|w| w.borrow().clone())
            .filter(|w| holds(w));
        let Some(window) = asked.or_else(|| app.orderedWindows().iter().find(|w| holds(w))) else {
            return;
        };
        let Some(content) = window.contentView() else {
            return;
        };
        // The content view's hit test takes a point of the window's frame
        // view, whose points are the window's own.
        let Some(hit) = content.hitTest(window.convertPointFromScreen(on_screen)) else {
            return;
        };
        DRAG_VIEW.with(|v| *v.borrow_mut() = Some(hit.clone()));
        hit
    } else {
        let Some(view) = DRAG_VIEW.with(|v| v.borrow().clone()) else {
            return;
        };
        view
    };
    let Some(window) = view.window() else {
        return;
    };
    let Some(synthetic) =
        objc2_app_kit::NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            window.convertPointFromScreen(on_screen),
            event.modifierFlags(),
            event.timestamp(),
            window.windowNumber(),
            None,
            0,
            1,
            1.0,
        )
    else {
        return;
    };
    // SAFETY: each selector is NSResponder's, which every view answers,
    // and takes the event.
    unsafe {
        match kind {
            NSEventType::LeftMouseDown => {
                let _: () = msg_send![&*view, mouseDown: &*synthetic];
            }
            NSEventType::LeftMouseDragged => {
                let _: () = msg_send![&*view, mouseDragged: &*synthetic];
            }
            _ => {
                let _: () = msg_send![&*view, mouseUp: &*synthetic];
                DRAG_VIEW.with(|v| *v.borrow_mut() = None);
            }
        }
    }
}

/// The window that a test's key belongs in when the app has no key window:
/// the front one, or the sheet on it. A test's app is never in front, so
/// AppKit has no key window to deliver the key to and would drop it. This is
/// the window that a person would be typing in, had they brought the app
/// forward. `None` while the app does have a key window, because AppKit then
/// delivers as usual.
fn keyboard_window_under_test(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(mtm);
    if app.keyWindow().is_some() {
        return None;
    }
    // The window that the app last gave the keyboard to, as a click would.
    // An app that is not in front does not reorder its windows when one is
    // made key, so the front window can be one that the person has left.
    let asked = KEYBOARD_WINDOW.with(|w| w.borrow().clone());
    let mut window = match asked {
        Some(w) if w.isVisible() => w,
        _ => app
            .orderedWindows()
            .iter()
            .find(|w| w.isVisible() && w.canBecomeKeyWindow())?,
    };
    while let Some(sheet) = window.attachedSheet() {
        window = sheet;
    }
    Some(window)
}

/// Deliver a key the way `NSApplication` would to a key window: key
/// equivalents first (the window's buttons, then the menus), then the
/// window's first responder.
fn deliver_key(window: &NSWindow, event: &objc2_app_kit::NSEvent) {
    // Tab on a control such as a pop-up or a button: a key window walks to
    // the next control itself, as it does for a person with keyboard
    // navigation on. A window that is not key does not, so the walk stopped
    // at the first pop-up (item 142). A text field's own editor moves on by
    // itself, and a canvas that walks its own handles keeps the key.
    const TAB: u16 = 48;
    if event.r#type() == objc2_app_kit::NSEventType::KeyDown
        && event.keyCode() == TAB
        && window.firstResponder().is_some_and(|r| {
            r.isKindOfClass(objc2_app_kit::NSControl::class())
                && !r.isKindOfClass(objc2_app_kit::NSText::class())
        })
    {
        if event
            .modifierFlags()
            .contains(objc2_app_kit::NSEventModifierFlags::Shift)
        {
            window.selectPreviousKeyView(None);
        } else {
            window.selectNextKeyView(None);
        }
        return;
    }
    if event.r#type() == objc2_app_kit::NSEventType::KeyDown {
        if window.performKeyEquivalent(event) {
            return;
        }
        let app = NSApplication::sharedApplication(window.mtm());
        if app
            .mainMenu()
            .is_some_and(|menu| menu.performKeyEquivalent(event))
        {
            return;
        }
    }
    window.sendEvent(event);
}

/// Run one command of the picture window on the open font, as the window's
/// own actor, and return its `result`; `None` once Cancel stopped it. The
/// command is stopped only outside a save, so a save is never torn.
fn run_boxes_command(
    place: &loveletter_format::SessionPlace,
    args: &[String],
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<Option<serde_json::Value>, String> {
    command_result(place.run_command(args, false, cancelled, |_| {}))
}

/// `line`, and `part` after a semicolon when it says something.
fn with_part(line: String, part: &str) -> String {
    if part.is_empty() {
        line
    } else {
        format!("{line}; {part}")
    }
}
