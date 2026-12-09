//! The main window: the menu bar, the font's row and the preview's row, the
//! preview, the glyph grid and the status line, laid out as the other two
//! apps lay them out. Every control carries the identifier that the
//! blackbox tests find it by and a name in words that Narrator reads.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use loveletter_font::{FontStore, GlyphStatus, RecentFonts};
use loveletter_format::FamilySession;
use loveletter_render::{SceneOptions, layout_sha, text_scene};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::captions::Captions;
use crate::command_sheet::CommandSheet;
use crate::glyph_grid::GlyphGrid;
use crate::identify::{identify, identify_named};
use crate::menus::{self, Menus};
use crate::picture::Picture;
use crate::settings::SettingsPage;
use crate::trimmed_text::TrimmedText;

/// What takes the file that a picker gives.
struct Fill(Box<dyn FnOnce(PathBuf)>);

impl std::fmt::Debug for Fill {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fill")
    }
}

/// The actor that the app records its changes under.
pub(crate) const ACTOR: &str = loveletter_font::join_marks::WINDOWS_APP;

/// The features that are on in the preview, and the language of its text.
type PreviewFeatures = (Vec<loveletter_font::AlternateFeature>, Option<String>);

/// How often the app looks for changes that other processes made.
const TICK_MS: i64 = 500;

/// A gap between two ticks that the log names: four ticks missed.
const LATE_TICK: std::time::Duration = std::time::Duration::from_secs(2);

/// A tick that the log names, with each of its parts that took longer than
/// [`SLOW_PART`]: the window answers nothing while a tick runs.
const SLOW_TICK: std::time::Duration = std::time::Duration::from_secs(1);
const SLOW_PART: std::time::Duration = std::time::Duration::from_millis(200);

/// The height of the preview strip, in pixels.
const PREVIEW_HEIGHT: f64 = 96.0;
/// The room for a row of glyphs below a cell's drawing (its name and its
/// badge) and the grid's margin, in pixels.
const MIN_GLYPHS_ROOM: f64 = 48.0;

type ScoreResult = loveletter_font::Result<loveletter_font::Score>;

/// What the shell owns for the lifetime of the window. WinUI runs on one
/// thread, so shared ownership through `Rc<RefCell>` is the platform's own
/// pattern.
#[derive(Debug)]
pub struct Shell {
    pub window: Window,
    /// The window's content: the menu bar, then the content area.
    root: Grid,
    /// The content area: the main content and, over it, the pages.
    area: Grid,
    /// The main content, which a page covers and disables while it shows.
    main: ContentControl,
    captions: Captions,
    menus: RefCell<Option<Menus>>,
    settings: RefCell<Option<SettingsPage>>,
    /// Font › More Commands…, a page over the content like Settings.
    command_sheet: RefCell<Option<Rc<CommandSheet>>>,
    /// The long work that runs now, which the tick follows.
    jobs: RefCell<Vec<Box<dyn crate::long_work::Job>>>,
    /// How many changes of this window wait for another process to let go
    /// of the font. While any does, the status line says that it is held.
    held_changes: Cell<usize>,
    /// The Check window while it is up, the review that fills it, and the
    /// rows: the check's own, and the release check's, which come first.
    check: RefCell<Option<crate::check::CheckView>>,
    /// The Notes sheet while it is up.
    notes: RefCell<Option<Rc<crate::notes::NotesView>>>,
    /// Edit › History…, while it is up.
    history: RefCell<Option<Rc<crate::history::HistoryView>>>,
    /// The Proof sheet while it is up.
    proof: RefCell<Option<Rc<crate::proof::ProofView>>>,
    /// The Join Check sheet while it is up.
    join_check: RefCell<Option<Rc<crate::join_check::JoinCheckView>>>,
    check_job: RefCell<loveletter_font::CheckJob>,
    check_rows: RefCell<Vec<loveletter_font::CheckRow>>,
    release_rows: RefCell<Vec<loveletter_font::CheckRow>>,
    /// Whether Fix or Release Check runs now.
    check_busy: Cell<bool>,
    /// What takes the file that the picker gives, while a picker is up.
    picked: RefCell<Option<Fill>>,
    /// The glyph to open: a glyph field of the command sheet starts with it.
    editor_field: TextBox,
    /// Edit: opens the glyph editor on the field's glyph.
    edit_button: Button,
    /// This style only, and the line that says where edits go.
    style_only: CheckBox,
    edit_scope: TextBlock,
    /// True while the window sets the box itself.
    scope_filling: Cell<bool>,
    status: TrimmedText,
    score: TrimmedText,
    last_change: TrimmedText,
    preview_text: TextBox,
    /// The preview's master chooser: the font's own style, then every
    /// master. `master_names` holds the names in its order.
    preview_master: ComboBox,
    /// The preview's Features button, the list that it opens, and, for
    /// each font by its file, the features that are on and the language of
    /// the text.
    features: Button,
    features_flyout: FlyoutBase,
    features_host: ContentControl,
    features_open: Cell<bool>,
    /// Set while the list closes, and while a press waits for that to
    /// open it again: a flyout that is closing does not open.
    features_closing: Cell<bool>,
    features_reopen: Cell<bool>,
    features_reopen_due: Cell<bool>,
    /// When the list last closed by itself. A click on the button closes
    /// an open list by light dismiss before the button hears it, and that
    /// click means close, not open again.
    features_closed_at: Cell<Option<std::time::Instant>>,
    preview_features: RefCell<std::collections::HashMap<PathBuf, PreviewFeatures>>,
    master_names: RefCell<Vec<String>>,
    master_filling: Cell<bool>,
    /// One slider for each axis of the font, and the point that they show.
    /// The sliders take the place of the master chooser only once a person
    /// has moved one, as on macOS and Linux.
    preview_axes: StackPanel,
    preview_location: RefCell<std::collections::BTreeMap<String, f64>>,
    preview_axes_touched: Cell<bool>,
    preview_axes_filling: Cell<bool>,
    preview: Rc<Picture>,
    /// The Vertical box, and where the preview stands: the strip or the pane.
    vertical: CheckBox,
    place: Rc<crate::preview_place::PreviewPlace>,
    /// The rows that the window's smallest size is measured from.
    font_row: Grid,
    preview_row: Grid,
    status_row: Grid,
    /// The smallest size last set for the window, in pixels.
    min_size: Cell<(i32, i32)>,
    grid: Rc<GlyphGrid>,
    /// Which style of the family is open. The list holds the family's styles
    /// and the open one is selected; choosing another opens that style.
    style_popup: ComboBox,
    /// Set while the popup is filled, so that filling it is not taken for a
    /// choice.
    style_filling: Cell<bool>,
    session: RefCell<Option<FamilySession>>,
    /// The changes that Undo and Redo name right now. Pressing one undoes or
    /// redoes exactly that change, never a newer one that it did not show.
    undo_target: Cell<Option<u64>>,
    redo_target: Cell<Option<u64>>,
    /// An undo (`true`) or a redo of a change that found the font held by
    /// another process. The tick makes it when the font is free.
    waiting_step: Cell<Option<(bool, u64)>>,
    /// Set while an undo or a redo is on its way.
    stepping: Cell<bool>,
    /// Menu actions that came while a change of this window was still on
    /// its way, in the order in which they came. Each runs once the
    /// window has taken in the changes before it, so that it acts on the
    /// font as it is then (see `when_settled`).
    waiting_actions: RefCell<WaitingActions>,
    tick: RefCell<Option<DispatcherQueueTimer>>,
    /// When the last tick began, to tell how long the window's thread went
    /// without one.
    last_tick: Cell<Option<std::time::Instant>>,
    /// A score being worked out on a background thread; the tick collects it.
    score_pending: RefCell<Option<std::sync::mpsc::Receiver<ScoreResult>>>,
    /// The font changed while a score was running: score again when it arrives.
    score_dirty: Cell<bool>,
    /// Whether a score has been shown since the font was opened.
    scored_once: Cell<bool>,
    /// The language chosen in the settings file at the last look, so that a
    /// choice made from the CLI shows in Settings.
    language_setting: Cell<Option<loveletter_font::Language>>,
}

thread_local! {
    /// The window, alive as long as it is open.
    static SHELL: RefCell<Option<Rc<Shell>>> = const { RefCell::new(None) };
}

/// Open the main window, with `font` in it when one is named.
pub fn open(font: Option<PathBuf>) -> Result<()> {
    let shell = Shell::build()?;
    crate::log::line("the window is built");
    SHELL.with(|s| *s.borrow_mut() = Some(shell.clone()));
    shell.window.Activate()?;
    crate::log::line("the window is shown");
    if let Some(path) = font {
        shell.open_path(&path);
    } else {
        shell.refresh();
    }
    shell.start_tick()?;
    Ok(())
}

/// An error in plain words: what could not be done, why, and the next step
/// when the error names one.
pub(crate) fn plain_error(what: &str, e: &loveletter_font::Error) -> String {
    let reason = loveletter_ui_text::message(&e.message);
    match e.hint.as_deref().map(loveletter_ui_text::message) {
        Some(next) => format!("{what}: {reason}. {next}"),
        None => format!("{what}: {reason}"),
    }
}

/// The font that a file chosen in the picker stands for: the UFO for a file
/// inside a `.ufo` folder, and the file itself otherwise.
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

/// Put `element` into `grid` at `row`, `column`.
fn place<E>(grid: &Grid, element: &E, row: i32, column: i32) -> Result<()>
where
    E: Interface,
    for<'a> &'a E: Param<UIElement> + Param<FrameworkElement>,
{
    Grid::SetRow(element, row)?;
    Grid::SetColumn(element, column)?;
    grid.cast::<IPanel>()?.Children()?.Append(element)
}

fn text_block(text: &str) -> Result<TextBlock> {
    let block = TextBlock::new()?;
    block.SetText(text)?;
    block
        .cast::<IFrameworkElement>()?
        .SetVerticalAlignment(VerticalAlignment::Center)?;
    Ok(block)
}

fn enable<E: Interface>(control: &E, enabled: bool) -> Result<()> {
    control.cast::<IControl>()?.SetIsEnabled(enabled)
}

/// The button at the right of a dialog that closes it: `caption` on it,
/// `id` for the tests. The dialog's own buttons take no identifier, so the
/// dialogs here bring their own.
fn closing_button(dialog: &ContentDialog, id: &str, caption: &str) -> Result<Button> {
    let button = Button::new()?;
    identify(&button, id)?;
    button
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(caption)?)?;
    button
        .cast::<IFrameworkElement>()?
        .SetHorizontalAlignment(HorizontalAlignment::Right)?;
    let closing = dialog.clone();
    button
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    Ok(button)
}

impl Shell {
    fn build() -> Result<Rc<Shell>> {
        let captions = Captions::default();
        let window = Window::new()?;
        window.SetTitle(ids::APP_NAME)?;
        crate::icon::set(&window);

        // The window's layout. The menu bar stands in the window's own first
        // row, above the content area, so that it stays in reach while a
        // page covers the content. The main content sits in a control, so
        // that a page over it can take the keyboard from it as one. Its
        // rows: the font's row, the preview's row, the preview, the glyphs
        // and the status line.
        let root: Grid = crate::markup::load(&format!(
            r#"<Grid {namespaces}>
  <Grid.RowDefinitions>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="*"/>
  </Grid.RowDefinitions>
  <!-- The content area holds the main content and, over it, the pages. -->
  <Grid x:Name="Area" Grid.Row="1">
    <ContentControl x:Name="Main" IsTabStop="False"
                    HorizontalContentAlignment="Stretch" VerticalContentAlignment="Stretch">
      <Grid>
        <Grid.RowDefinitions>
          <RowDefinition Height="Auto"/>
          <RowDefinition Height="Auto"/>
          <RowDefinition Height="Auto"/>
          <RowDefinition Height="*"/>
          <RowDefinition Height="Auto"/>
        </Grid.RowDefinitions>
        <Grid.ColumnDefinitions>
          <ColumnDefinition Width="*"/>
          <ColumnDefinition Width="Auto"/>
        </Grid.ColumnDefinitions>
        <!-- The font's row: which style, where edits go, and at the right the glyph to open. -->
        <Grid x:Name="FontRow" Grid.Row="0" ColumnSpacing="8" Margin="16,12,16,0">
          <Grid.ColumnDefinitions>
            <ColumnDefinition Width="Auto"/>
            <ColumnDefinition Width="Auto"/>
            <ColumnDefinition Width="*"/>
            <ColumnDefinition Width="Auto"/>
            <ColumnDefinition Width="Auto"/>
          </Grid.ColumnDefinitions>
          <ComboBox x:Name="Style" Grid.Column="0" IsEnabled="False"/>
          <CheckBox x:Name="StyleOnly" Grid.Column="1" IsEnabled="False"/>
          <TextBlock x:Name="EditScope" Grid.Column="2" VerticalAlignment="Center"
                     TextTrimming="CharacterEllipsis"/>
          <TextBox x:Name="Glyph" Grid.Column="3" Width="140" IsEnabled="False"/>
          <!-- Edit opens the glyph that the field names; it is grey while no
               font is open, as every control that cannot act is. -->
          <Button x:Name="Edit" Grid.Column="4" IsEnabled="False"/>
        </Grid>
        <!-- The preview's row: the line of text takes the width, and the controls
             for how it is drawn sit beside it. -->
        <Grid x:Name="PreviewRow" Grid.Row="1" ColumnSpacing="8" Margin="16,8,16,0">
          <Grid.ColumnDefinitions>
            <ColumnDefinition Width="*"/>
            <ColumnDefinition Width="Auto"/>
            <ColumnDefinition Width="Auto"/>
            <ColumnDefinition Width="Auto"/>
            <ColumnDefinition Width="Auto"/>
          </Grid.ColumnDefinitions>
          <TextBox x:Name="PreviewText" Grid.Column="0" MinWidth="{preview_text_min_width}"/>
          <Button x:Name="Features" Grid.Column="1">
            <FlyoutBase.AttachedFlyout>
              <Flyout x:Name="FeaturesFlyout">
                <ContentControl x:Name="FeaturesHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
              </Flyout>
            </FlyoutBase.AttachedFlyout>
          </Button>
          <CheckBox x:Name="Vertical" Grid.Column="2" IsEnabled="False"/>
          <ComboBox x:Name="Master" Grid.Column="3"/>
          <!-- One slider for each axis of the font, while it has axes: the
               preview is drawn at that point between the masters. -->
          <StackPanel x:Name="PreviewAxes" Grid.Column="4" Orientation="Horizontal" Spacing="8"/>
        </Grid>
        <!-- The preview: the line of text drawn with the font. The code puts its
             drawing surface here, or in the pane while it sets a column. -->
        <Grid x:Name="PreviewHost" Grid.Row="2" Height="{preview_height}" Margin="16,8,16,0"/>
        <!-- The column pane: while the preview sets a column, it stands here at
             the window's right edge, as tall as the window. A person drags the
             divider at its left edge to make it wider or narrower. -->
        <Grid x:Name="PaneSlot" Grid.Column="1" Grid.RowSpan="5" Visibility="Collapsed"
              Margin="0,12,16,8">
          <Grid x:Name="PaneContent">
            <Grid.ColumnDefinitions>
              <ColumnDefinition Width="8"/>
              <ColumnDefinition Width="*"/>
            </Grid.ColumnDefinitions>
            <Grid.RowDefinitions>
              <RowDefinition Height="*"/>
              <RowDefinition Height="Auto"/>
            </Grid.RowDefinitions>
            <Grid x:Name="DividerSlot" Grid.RowSpan="2">
              <Border x:Name="PaneDivider" Background="Transparent" BorderThickness="1,0,0,0"
                      BorderBrush="{{ThemeResource DividerStrokeColorDefaultBrush}}"/>
            </Grid>
            <Grid x:Name="ColumnHost" Grid.Column="1"/>
            <TextBlock x:Name="ColumnPairs" Grid.Column="1" Grid.Row="1"
                       TextWrapping="Wrap" Margin="0,8,0,0"/>
          </Grid>
        </Grid>
        <!-- The glyphs. The code puts the grid here. -->
        <Grid x:Name="GlyphsHost" Grid.Row="3" Margin="12,12,12,0"/>
        <!-- The status line: the font's glyphs by status, whether the font is done,
             and what another process last did to it. The panels give each text
             its place, and Windows cuts a text that is longer than its place.
             The status at the left takes what it needs, up to the whole row.
             What the last change did, at the right, takes what it needs of the
             rest. The score between them takes what is left. No code sets a
             width here: a width that code set from the row's own width made
             the row grow without end (a layout cycle). -->
        <Grid x:Name="StatusRow" Grid.Row="4" Margin="16,8,16,8">
          <RelativePanel>
            <TextBlock x:Name="StatusLine" RelativePanel.AlignLeftWithPanel="True"
                       RelativePanel.AlignVerticalCenterWithPanel="True"
                       TextTrimming="CharacterEllipsis"/>
            <RelativePanel RelativePanel.RightOf="StatusLine"
                           RelativePanel.AlignRightWithPanel="True"
                           RelativePanel.AlignVerticalCenterWithPanel="True">
              <TextBlock x:Name="Score" Margin="8,0,0,0"
                         RelativePanel.AlignLeftWithPanel="True"
                         RelativePanel.LeftOf="LastChange"
                         RelativePanel.AlignVerticalCenterWithPanel="True"
                         TextTrimming="CharacterEllipsis"/>
              <TextBlock x:Name="LastChange" Margin="8,0,0,0" Opacity="0.7"
                         RelativePanel.AlignRightWithPanel="True"
                         RelativePanel.AlignVerticalCenterWithPanel="True"
                         TextTrimming="CharacterEllipsis"/>
            </RelativePanel>
          </RelativePanel>
        </Grid>
      </Grid>
    </ContentControl>
  </Grid>
</Grid>"#,
            namespaces = crate::markup::NAMESPACES,
            preview_height = PREVIEW_HEIGHT,
            preview_text_min_width = ids::PREVIEW_TEXT_MIN_WIDTH,
        ))?;
        let area: Grid = crate::markup::find(&root, "Area")?;
        let main: ContentControl = crate::markup::find(&root, "Main")?;

        // What the markup cannot know: the identifiers, and the captions,
        // which follow the language.
        let style_popup: ComboBox = crate::markup::find(&root, "Style")?;
        identify(&style_popup, ids::STYLE_POPUP)?;
        captions.name(&style_popup, || tr!("Style").to_owned())?;
        let style_only: CheckBox = crate::markup::find(&root, "StyleOnly")?;
        identify(&style_only, ids::STYLE_ONLY)?;
        captions.content(&style_only, || tr!("This style only").to_owned())?;
        captions.name(&style_only, || tr!("This style only").to_owned())?;
        let edit_scope: TextBlock = crate::markup::find(&root, "EditScope")?;
        identify(&edit_scope, ids::EDIT_SCOPE)?;
        // The field names the glyph that the command sheet starts a glyph
        // field with.
        let editor_field: TextBox = crate::markup::find(&root, "Glyph")?;
        identify(&editor_field, ids::EDITOR_GLYPH_FIELD)?;
        captions.placeholder(&editor_field, || tr!("Glyph to edit").to_owned())?;
        captions.name(&editor_field, || tr!("Glyph to edit").to_owned())?;
        let edit_button: Button = crate::markup::find(&root, "Edit")?;
        identify(&edit_button, ids::EDITOR_OPEN)?;
        captions.content(&edit_button, || tr!("Edit").to_owned())?;
        captions.name(&edit_button, || tr!("Edit").to_owned())?;

        let preview_text: TextBox = crate::markup::find(&root, "PreviewText")?;
        preview_text.SetText(ids::PREVIEW_DEFAULT_TEXT)?;
        identify(&preview_text, ids::PREVIEW_TEXT)?;
        captions.placeholder(&preview_text, || tr!("Type to preview").to_owned())?;
        captions.name(&preview_text, || tr!("Preview text").to_owned())?;
        let features: Button = crate::markup::find(&root, "Features")?;
        identify(&features, ids::PREVIEW_FEATURES)?;
        // The caption names the features that are on and the language of
        // the text, so the preview's state shows without opening the list.
        captions.content(&features, || {
            Shell::current().map_or_else(
                || ids::preview_features_title(&[] as &[loveletter_font::AlternateFeature], None),
                |shell| shell.features_title(),
            )
        })?;
        let features_flyout: FlyoutBase = crate::markup::find(&root, "FeaturesFlyout")?;
        let features_host: ContentControl = crate::markup::find(&root, "FeaturesHost")?;
        captions.help(&features, || {
            tr!("Show the alternates of a feature in the preview").to_owned()
        })?;
        let vertical: CheckBox = crate::markup::find(&root, "Vertical")?;
        identify(&vertical, ids::PREVIEW_VERTICAL)?;
        captions.content(&vertical, || tr!("Vertical").to_owned())?;
        captions.name(&vertical, || tr!("Vertical").to_owned())?;
        captions.help(&vertical, || {
            tr!("Set the preview as a column, top to bottom, in a pane at the right").to_owned()
        })?;
        let master: ComboBox = crate::markup::find(&root, "Master")?;
        identify(&master, ids::PREVIEW_MASTER)?;
        captions.name(&master, || tr!("Preview master").to_owned())?;
        master
            .cast::<IItemsControl>()?
            .Items()?
            .Append(&PropertyValue::CreateString(ids::PREVIEW_DEFAULT_MASTER)?)?;
        master.cast::<ISelector>()?.SetSelectedIndex(0)?;
        let preview_axes: StackPanel = crate::markup::find(&root, "PreviewAxes")?;
        identify(&preview_axes, ids::PREVIEW_AXES)?;
        captions.name(&preview_axes, || tr!("Axes").to_owned())?;

        crate::log::line("the window: its rows are found");
        // The preview's drawing surface.
        let preview = Picture::new(ids::PREVIEW_VIEW, tr!("Preview"))?;
        captions.name(&preview.element, || tr!("Preview").to_owned())?;
        let strip: Grid = crate::markup::find(&root, "PreviewHost")?;
        strip
            .cast::<IPanel>()?
            .Children()?
            .Append(&preview.element)?;
        let preview_place = crate::preview_place::PreviewPlace::new(
            root.cast()?,
            strip,
            crate::markup::find(&root, "PaneSlot")?,
            crate::markup::find(&root, "PaneContent")?,
            crate::markup::find(&root, "ColumnHost")?,
            crate::markup::find(&root, "ColumnPairs")?,
            crate::markup::find(&root, "DividerSlot")?,
            crate::markup::find(&root, "PaneDivider")?,
            preview.element.clone(),
        )?;
        let font_row: Grid = crate::markup::find(&root, "FontRow")?;
        let preview_row: Grid = crate::markup::find(&root, "PreviewRow")?;
        let status_row: Grid = crate::markup::find(&root, "StatusRow")?;

        crate::log::line("the window: the preview is built");
        // The glyphs.
        // A cell asks for its glyph's drawing when it comes on screen. The
        // font may be held for a moment by an undo, and the cell then stays
        // empty until the refresh that follows.
        let glyph_grid = GlyphGrid::new(|name| {
            SHELL.with(|shell| {
                let shell = shell.try_borrow().ok()?;
                let session = shell.as_ref()?.session.try_borrow().ok()?;
                let font = session.as_ref()?.font();
                let glyph = font.glyph(name).ok()?;
                loveletter_render::glyph_scene(font, glyph, &SceneOptions::SHAPE).ok()
            })
        })?;
        captions.name(&glyph_grid.view, || tr!("Glyphs").to_owned())?;
        crate::markup::find::<_, Grid>(&root, "GlyphsHost")?
            .cast::<IPanel>()?
            .Children()?
            .Append(&glyph_grid.view)?;

        crate::log::line("the window: the glyphs are built");
        let status = TrimmedText::new(crate::markup::find(&root, "StatusLine")?)?;
        status.set_text(ids::status_no_font())?;
        identify(status.block(), ids::STATUS_LABEL)?;
        let score = TrimmedText::new(crate::markup::find(&root, "Score")?)?;
        identify(score.block(), ids::SCORE_LABEL)?;
        let last_change = TrimmedText::new(crate::markup::find(&root, "LastChange")?)?;
        identify(last_change.block(), ids::LAST_CHANGE_LABEL)?;

        // The window's own element takes no automation properties, and a
        // panel has none, so the root of the content is a pane with the
        // window's identifier; the driver reaches the window from there.
        window.SetContent(&crate::picture::pane(
            ids::WINDOW_MAIN,
            ids::APP_NAME,
            &root.cast()?,
        )?)?;

        let shell = Rc::new(Shell {
            window,
            root,
            area,
            main,
            captions,
            menus: RefCell::new(None),
            settings: RefCell::new(None),
            command_sheet: RefCell::new(None),
            jobs: RefCell::new(Vec::new()),
            held_changes: Cell::new(0),
            check: RefCell::new(None),
            notes: RefCell::new(None),
            history: RefCell::new(None),
            join_check: RefCell::new(None),
            proof: RefCell::new(None),
            check_job: RefCell::new(loveletter_font::CheckJob::new()),
            check_rows: RefCell::new(Vec::new()),
            release_rows: RefCell::new(Vec::new()),
            check_busy: Cell::new(false),
            picked: RefCell::new(None),
            editor_field,
            edit_button: edit_button.clone(),
            style_only: style_only.clone(),
            edit_scope: edit_scope.clone(),
            scope_filling: Cell::new(false),
            status,
            score,
            last_change,
            preview_text,
            preview_master: master,
            features: features.clone(),
            features_flyout,
            features_host,
            features_open: Cell::new(false),
            features_closing: Cell::new(false),
            features_reopen: Cell::new(false),
            features_reopen_due: Cell::new(false),
            features_closed_at: Cell::new(None),
            preview_features: RefCell::new(std::collections::HashMap::new()),
            master_names: RefCell::new(vec![ids::PREVIEW_DEFAULT_MASTER.to_owned()]),
            master_filling: Cell::new(false),
            preview_axes,
            preview_location: RefCell::new(std::collections::BTreeMap::new()),
            preview_axes_touched: Cell::new(false),
            preview_axes_filling: Cell::new(false),
            preview,
            vertical: vertical.clone(),
            place: preview_place,
            font_row,
            preview_row,
            status_row,
            min_size: Cell::new((0, 0)),
            grid: glyph_grid,
            style_popup,
            style_filling: Cell::new(false),
            session: RefCell::new(None),
            undo_target: Cell::new(None),
            redo_target: Cell::new(None),
            waiting_step: Cell::new(None),
            stepping: Cell::new(false),
            waiting_actions: RefCell::new(WaitingActions::default()),
            tick: RefCell::new(None),
            last_tick: Cell::new(None),
            score_pending: RefCell::new(None),
            score_dirty: Cell::new(false),
            scored_once: Cell::new(false),
            language_setting: Cell::new(loveletter_font::Settings::load().language),
        });

        crate::log::line("the window: its parts are made; the menus next");
        // The menu bar, whose handlers reach the shell.
        let menus = menus::build(&shell, &shell.captions)?;
        place(&shell.root, &menus.bar, 0, 0)?;
        *shell.menus.borrow_mut() = Some(menus);

        // The Settings page, over the main content, hidden until asked for.
        let settings = SettingsPage::new(&shell, &shell.captions)?;
        shell
            .area
            .cast::<IPanel>()?
            .Children()?
            .Append(&settings.pane)?;
        *shell.settings.borrow_mut() = Some(settings);

        // The command sheet, over the main content too.
        let sheet = CommandSheet::new(&shell)?;
        shell
            .area
            .cast::<IPanel>()?
            .Children()?
            .Append(&sheet.pane)?;
        *shell.command_sheet.borrow_mut() = Some(sheet);

        // This style only, in the main window: the same scope as the
        // editor's box.
        let weak = Rc::downgrade(&shell);
        shell
            .style_only
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                if let Some(shell) = weak.upgrade()
                    && !shell.scope_filling.get()
                {
                    let only = shell
                        .style_only
                        .cast::<IToggleButton>()
                        .and_then(|t| t.IsChecked())
                        .unwrap_or(false);
                    shell.set_scope_only(only);
                }
            })?
            .forget();
        // Vertical sets the preview as a column, in the pane at the right.
        let weak = Rc::downgrade(&shell);
        shell
            .vertical
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    let on = shell
                        .vertical
                        .cast::<IToggleButton>()
                        .and_then(|t| t.IsChecked())
                        .unwrap_or(false);
                    shell.set_column(on);
                }
            })?
            .forget();
        // The window is never smaller than its rows need.
        let weak = Rc::downgrade(&shell);
        shell
            .root
            .cast::<IFrameworkElement>()?
            .Loaded(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    shell.restore_size();
                    shell.fit_min_size(false);
                }
            })?
            .forget();
        // Closing the window keeps its size for the next start, as Quit does.
        let weak = Rc::downgrade(&shell);
        shell
            .window
            .Closed(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    shell.keep_size();
                }
            })?
            .forget();
        // Edit opens the glyph that the field names.
        shell
            .edit_button
            .cast::<IButtonBase>()?
            .Click(|_, _| crate::editor::open_from_field())?
            .forget();
        // The Glyph menu follows the field as a name is typed.
        let weak = Rc::downgrade(&shell);
        shell
            .editor_field
            .TextChanged(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    shell.offer_for_field();
                }
            })?
            .forget();
        // The preview follows the text as it is typed.
        let weak = Rc::downgrade(&shell);
        shell
            .preview_text
            .TextChanged(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    shell.update_preview();
                }
            })?
            .forget();
        // The Features button opens and closes its list, filled anew each
        // time from the font as it is.
        let weak = Rc::downgrade(&shell);
        shell
            .features
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    shell.toggle_features();
                }
            })?
            .forget();
        let flyout = shell.features_flyout.cast::<IFlyoutBase>()?;
        let weak = Rc::downgrade(&shell);
        flyout
            .Opened(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    shell.features_open.set(true);
                }
            })?
            .forget();
        let weak = Rc::downgrade(&shell);
        flyout
            .Closed(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    // Closed by itself (light dismiss), not by the button.
                    if !shell.features_closing.get() {
                        shell
                            .features_closed_at
                            .set(Some(std::time::Instant::now()));
                    }
                    shell.features_open.set(false);
                    shell.features_closing.set(false);
                    // A flyout does not open from its own Closed event, so
                    // a press that waited opens it on the next tick.
                    if shell.features_reopen.replace(false) {
                        shell.features_reopen_due.set(true);
                    }
                }
            })?
            .forget();
        // The preview is drawn with the master that the person picks.
        let weak = Rc::downgrade(&shell);
        shell
            .preview_master
            .cast::<ISelector>()?
            .SelectionChanged(move |_, _| {
                if let Some(shell) = weak.upgrade()
                    && !shell.master_filling.get()
                {
                    shell.update_preview();
                }
            })?
            .forget();
        // Choosing a style opens it, as the style switcher does in the other
        // two apps.
        let weak = Rc::downgrade(&shell);
        shell
            .style_popup
            .cast::<ISelector>()?
            .SelectionChanged(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    shell.switch_style();
                }
            })?
            .forget();
        // When the window closes, the app ends with it.
        shell
            .window
            .Closed(move |_, _| {
                SHELL.with(|s| s.borrow_mut().take());
            })?
            .forget();
        Ok(shell)
    }

    /// Open the font at `path`. A font that cannot be read is reported on
    /// the status line, in plain words.
    pub fn open_path(&self, path: &Path) {
        match FamilySession::open(path, None, ACTOR) {
            Ok(session) => {
                self.replace_session(session);
                let _ = RecentFonts::update(|r| r.add(path));
                self.refresh();
            }
            Err(e) => {
                // A status line is easy to miss in a window that looks
                // empty. So the reason and the next step go in a dialog too.
                let reason = loveletter_ui_text::message(&e.message);
                let next = e.hint.as_deref().map(loveletter_ui_text::message);
                let title = tr!("Could not open the font");
                let line = match &next {
                    Some(next) => format!("{title}: {reason}. {next}"),
                    None => format!("{title}: {reason}"),
                };
                let _ = self.status.set_text(&line);
                let detail = match &next {
                    Some(next) => format!("{reason}\n\n{next}"),
                    None => reason,
                };
                self.alert_soon(ids::OPEN_FAILED_ALERT, title, &detail, ids::OPEN_FAILED_OK);
            }
        }
    }

    /// Show `session` in place of the font that the window showed. What the
    /// window said about the old font goes: its last change, a history step
    /// that waited, and a score still being worked out, which would
    /// otherwise arrive as the new font's.
    fn replace_session(&self, session: FamilySession) {
        *self.session.borrow_mut() = Some(session);
        let _ = self.last_change.set_text("");
        self.waiting_step.set(None);
        *self.score_pending.borrow_mut() = None;
        self.score_dirty.set(false);
        self.scored_once.set(false);
    }

    /// Show an alert once the window has laid itself out: a dialog asked
    /// for before the first layout has nowhere to go.
    fn alert_soon(&self, id: &'static str, title: &str, message: &str, button_id: &'static str) {
        let (title, message) = (title.to_owned(), message.to_owned());
        let queued = DispatcherQueue::GetForCurrentThread().and_then(|queue| {
            queue.TryEnqueueWithPriority(
                DispatcherQueuePriority::Low,
                &DispatcherQueueHandler::new(move || {
                    SHELL.with(|s| {
                        if let Some(shell) = s.borrow().as_ref()
                            && let Err(e) = shell.alert(id, &title, &message, button_id)
                        {
                            crate::log::line(&format!("the alert `{id}` could not be shown: {e}"));
                        }
                    });
                }),
            )
        });
        if let Err(e) = queued {
            crate::log::line(&format!("the alert `{id}` could not be queued: {e}"));
        }
    }

    /// A dialog with a title, a message in plain words, and one button that
    /// closes it. The button carries `button_id`, the dialog `id`.
    fn alert(&self, id: &str, title: &str, message: &str, button_id: &str) -> Result<()> {
        let dialog = crate::markup::dialog()?;
        identify(&dialog, id)?;
        AutomationProperties::SetName(&dialog, title)?;
        dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
        let lines = StackPanel::new()?;
        lines.SetSpacing(12.0)?;
        let text = TextBlock::new()?;
        text.SetText(message)?;
        text.SetTextWrapping(TextWrapping::Wrap)?;
        let children = lines.cast::<IPanel>()?.Children()?;
        children.Append(&text)?;
        children.Append(&closing_button(&dialog, button_id, tr!("OK"))?)?;
        dialog.cast::<IContentControl>()?.SetContent(&lines)?;
        dialog
            .cast::<IUIElement>()?
            .SetXamlRoot(&self.root.cast::<IUIElement>()?.XamlRoot()?)?;
        let _shown = dialog.ShowAsync()?;
        Ok(())
    }

    /// Show the font as it is now: the status line, the glyphs, the
    /// preview, the history items and the recent list.
    pub fn refresh(&self) {
        let _ = self.refresh_now();
    }

    fn refresh_now(&self) -> Result<()> {
        {
            let guard = self.session.borrow();
            match guard.as_ref() {
                Some(session) => {
                    let font = session.font();
                    let (mut placeholder, mut derived, mut designed) = (0, 0, 0);
                    for g in font.glyphs.values() {
                        match g.status {
                            GlyphStatus::Placeholder => placeholder += 1,
                            GlyphStatus::Derived => derived += 1,
                            GlyphStatus::Designed => designed += 1,
                        }
                    }
                    let mut status =
                        ids::status_line(font.glyphs.len(), placeholder, derived, designed);
                    // Joined forms that an older Loveletter drew: said next
                    // to the counts, so that a font opened after an update
                    // shows it before anything is built.
                    if loveletter_font::JoinState::of(font).stale() {
                        status.push_str("; ");
                        status.push_str(&ids::joins_stale_line());
                    }
                    if self.held_changes.get() > 0 {
                        status = ids::waiting_for_another_process_line();
                    }
                    self.status.set_text(&status)?;
                    self.window.SetTitle(&format!(
                        "{} {} \u{2014} {}",
                        font.info.family,
                        session.style(),
                        ids::APP_NAME
                    ))?;
                    self.grid.show(Some(font), &session.overridden())?;
                    enable(&self.editor_field, true)?;
                    enable(&self.edit_button, true)?;
                    enable(&self.vertical, true)?;
                    // This style only: offered in a family of more than one
                    // style; the line says where the edits stay.
                    let only = session.only();
                    self.scope_filling.set(true);
                    enable(&self.style_only, session.styles().len() > 1)?;
                    self.style_only
                        .cast::<IToggleButton>()?
                        .SetIsChecked(Some(only))?;
                    self.scope_filling.set(false);
                    self.edit_scope.SetText(&if only {
                        ids::edit_scope_line(&session.style())
                    } else {
                        String::new()
                    })?;
                    self.tick_states(font.vertical, !font.proportional.is_empty());
                    if let Some(menus) = self.menus.borrow().as_ref() {
                        let _ = menus
                            .natural_variation
                            .SetIsChecked(font.natural_variation.is_some());
                        let _ = menus
                            .join_letters
                            .SetIsChecked(loveletter_font::cursive::is_joined(font));
                        let _ = enable(&menus.stop_auto_kern, font.auto_kerning.is_some());
                    }
                    self.show_pen_policy(
                        !font.weight_policy.is_even_colour(),
                        loveletter_font::weight_policy::scales_left(font),
                    );
                }
                None => {
                    self.status.set_text(ids::status_no_font())?;
                    self.window.SetTitle(ids::APP_NAME)?;
                    self.grid.show(None, &Default::default())?;
                    enable(&self.editor_field, false)?;
                    enable(&self.edit_button, false)?;
                    enable(&self.vertical, false)?;
                    self.tick_states(false, false);
                    self.show_pen_policy(false, 0);
                }
            }
        }
        self.update_preview();
        self.offer_for_field();
        // The rows may have grown: a second style shows the style's popup.
        self.fit_min_size(false);
        // The Check window follows the font, whoever changed it.
        if self.check.borrow().is_some() {
            self.request_check();
        }
        crate::notes::refresh(self);
        crate::history::refresh(self);
        crate::kerning_pairs::refresh(self);
        // The Features list, while open, follows the font too.
        if self.features_open.get()
            && let Some(shell) = Shell::current()
        {
            let _ = shell.fill_features();
        }
        crate::join_check::refresh(self);
        crate::editor::refresh(self);
        crate::kerning_check::refresh(self);
        crate::compare_text::refresh();
        crate::compose_han::refresh(self);
        // The Proof sheet, while open, proofs again after every change.
        if let Some(view) = self.proof_view() {
            view.request(self);
        }
        self.update_history_items()?;
        self.fill_styles();
        self.queue_score();
        self.rebuild_recent()
    }

    /// Fill the style switcher with the family's styles and select the open
    /// one. A family of one style, or no font at all, leaves it disabled: the
    /// popup then names what is open and offers nothing that it cannot do.
    fn fill_styles(&self) {
        if let Err(e) = self.fill_styles_now() {
            crate::log::line(&format!("the style switcher could not be filled: {e}"));
        }
    }

    fn fill_styles_now(&self) -> Result<()> {
        self.style_filling.set(true);
        let result = (|| {
            let items = self.style_popup.cast::<IItemsControl>()?.Items()?;
            items.Clear()?;
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                enable(&self.style_popup, false)?;
                return Ok(());
            };
            let mut names: Vec<String> = session.styles().into_iter().map(|s| s.name).collect();
            if names.is_empty() {
                names.push(session.style());
            }
            let open = session.style();
            for name in &names {
                items.Append(&PropertyValue::CreateString(name)?)?;
            }
            let index = names.iter().position(|n| *n == open).unwrap_or(0) as i32;
            self.style_popup
                .cast::<ISelector>()?
                .SetSelectedIndex(index)?;
            enable(&self.style_popup, names.len() > 1)?;
            Ok(())
        })();
        self.style_filling.set(false);
        result
    }

    /// Open the style that the switcher shows in place of the open one. The
    /// scope (this style only) carries over, as it does in the other two
    /// apps. A style chosen while an undo or a redo is on its way opens once the
    /// change has landed, as a menu item waits (`when_settled`): an undo on
    /// its way may be bringing that style back.
    pub fn switch_style(&self) {
        if self.style_filling.get() {
            return;
        }
        let Ok(index) = self
            .style_popup
            .cast::<ISelector>()
            .and_then(|s| s.SelectedIndex())
        else {
            return;
        };
        let names: Vec<String> = {
            let guard = self.session.borrow();
            match guard.as_ref() {
                Some(session) => session.styles().into_iter().map(|s| s.name).collect(),
                None => return,
            }
        };
        let Some(chosen) = usize::try_from(index)
            .ok()
            .and_then(|i| names.get(i))
            .cloned()
        else {
            return;
        };
        self.when_settled(move || {
            if let Some(shell) = Shell::current() {
                shell.open_style(&chosen);
            }
        });
    }

    /// Open the style `chosen` of the family in place of the open one. A
    /// style that the family no longer has leaves the open one, and the
    /// switcher shows the styles there are.
    fn open_style(&self, chosen: &str) {
        let (path, only, open, names) = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return;
            };
            let Some(path) = session.store().designspace_path() else {
                return;
            };
            let names: Vec<String> = session.styles().into_iter().map(|s| s.name).collect();
            (path.to_path_buf(), session.only(), session.style(), names)
        };
        if chosen == open {
            return;
        }
        if !names.iter().any(|name| name == chosen) {
            self.fill_styles();
            return;
        }
        match FamilySession::open(&path, Some(chosen), ACTOR) {
            Ok(mut session) => {
                session.set_only(only);
                self.replace_session(session);
                self.refresh();
            }
            Err(e) => {
                let line = format!(
                    "{}: {}",
                    tr!("Could not open the style"),
                    loveletter_ui_text::message(&e.message)
                );
                let _ = self.status.set_text(&line);
                self.fill_styles();
            }
        }
    }

    /// Draw the preview line with the font, as `layout` lays it out.
    fn update_preview(&self) {
        let _ = self.update_preview_now();
    }

    fn update_preview_now(&self) -> Result<()> {
        self.rebuild_master_names()?;
        self.rebuild_preview_axes()?;
        let master = self.selected_master();
        let text = self.preview_text.Text()?;
        let guard = self.session.borrow();
        let Some(session) = guard.as_ref() else {
            return self.preview.show(None, ids::preview_value("-"));
        };
        // The font's own style is the font that the session holds, so it
        // is borrowed. A master is drawn from it.
        let own = session.font();
        let drawn = if self.preview_axes_touched.get() {
            // A slider that a person moved takes the place of the master.
            std::borrow::Cow::Owned(
                loveletter_font::interpolate(own, &self.preview_location.borrow())
                    .unwrap_or_else(|_| own.clone()),
            )
        } else if master == ids::PREVIEW_DEFAULT_MASTER || master == own.info.style_name {
            std::borrow::Cow::Borrowed(own)
        } else {
            std::borrow::Cow::Owned(
                loveletter_font::drawn_as(own, &master).unwrap_or_else(|_| own.clone()),
            )
        };
        let font: &loveletter_font::Font = &drawn;
        // The features that are on and that the font still has alternates
        // under, and the language, while the font has its forms.
        let (on, language) = self.preview_features_on();
        let shipped = loveletter_font::alternates::features(own);
        let on: Vec<loveletter_font::AlternateFeature> = on
            .into_iter()
            .filter(|f| shipped.iter().any(|s| s.tag == f.tag()))
            .collect();
        let language = language.filter(|l| {
            shipped
                .iter()
                .any(|s| s.language.as_deref() == Some(l.as_str()))
        });
        let _ = self.features.cast::<IContentControl>().and_then(|c| {
            c.SetContent(&PropertyValue::CreateString(&ids::preview_features_title(
                &on,
                language.as_deref(),
            ))?)
        });
        if self.place.is_column() {
            // A column, as `render text --vertical` sets it, with the
            // vertical kerns that it sets counted as that command counts them.
            let columns =
                loveletter_render::break_columns(font, &text, None, &on, language.as_deref());
            let scene = loveletter_render::column_scene(
                font,
                &columns,
                loveletter_render::natural_line_height(font),
                None,
                &SceneOptions::SHAPE,
            )
            .ok()
            .map(|(scene, _)| scene);
            let pairs: usize = columns
                .iter()
                .map(|c| loveletter_font::vertical_kerning::column_pairs(font, c))
                .sum();
            self.place
                .pairs
                .SetText(&ids::column_pairs_caption(pairs))?;
            self.place.fit(scene.as_ref());
            let value = ids::preview_column_value(&loveletter_render::columns_sha(font, &columns));
            return self.preview.show(scene, value);
        }
        let layout = loveletter_font::layout_text_in(font, &text, &on, language.as_deref());
        let scene = text_scene(font, &layout, &SceneOptions::SHAPE).ok();
        self.preview
            .show(scene, ids::preview_value(&layout_sha(font, &layout)))
    }

    /// Vertical ticked (`true`) or unticked: the preview moves to the pane
    /// at the right edge and sets a column, or back to the strip. The window
    /// widens when the rows and the pane do not both fit.
    fn set_column(&self, on: bool) {
        let _ = self.place.show_column(on);
        self.update_preview();
        self.fit_min_size(on);
    }

    /// The size that the person last left the window at, from the app's
    /// own `settings.json` (`w x h` in pixels at a scale of 1), as the Linux
    /// app keeps it. A test run's window is never another's, because a run
    /// has a settings file of its own.
    fn restore_size(&self) {
        let Some(saved) = loveletter_font::Settings::load().window_frame else {
            return;
        };
        let Some((width, height)) = saved.split_once('x') else {
            return;
        };
        let (Ok(width), Ok(height)) = (width.trim().parse::<f64>(), height.trim().parse::<f64>())
        else {
            return;
        };
        if width < 600.0 || height < 320.0 {
            return;
        }
        let scale = self
            .root
            .cast::<IUIElement>()
            .and_then(|r| r.XamlRoot())
            .and_then(|r| r.RasterizationScale())
            .unwrap_or(1.0);
        if let Ok(app_window) = self.window.cast::<IWindow2>().and_then(|w| w.AppWindow()) {
            let _ = app_window.Resize(SizeInt32 {
                width: (width * scale).round() as i32,
                height: (height * scale).round() as i32,
            });
        }
    }

    /// Keep the window's size in `settings.json`, where the next start finds
    /// it (see [`Self::restore_size`]).
    fn keep_size(&self) {
        let Ok(app_window) = self.window.cast::<IWindow2>().and_then(|w| w.AppWindow()) else {
            return;
        };
        let Ok(size) = app_window.Size() else {
            return;
        };
        let scale = self
            .root
            .cast::<IUIElement>()
            .and_then(|r| r.XamlRoot())
            .and_then(|r| r.RasterizationScale())
            .unwrap_or(1.0);
        let (width, height) = (
            (f64::from(size.width) / scale).round() as i32,
            (f64::from(size.height) / scale).round() as i32,
        );
        if width >= 600 && height >= 320 {
            let _ = loveletter_font::Settings::update(|s| {
                s.window_frame = Some(format!("{width}x{height}"));
            });
        }
    }

    /// Keep the window at least as large as its rows need: the widest of
    /// the font's row and the preview's row beside the pane while it is
    /// open, and every row's height with room for a row of glyphs. The
    /// status row adds its height and no width: Windows cuts its texts to
    /// the window's width (the markup says how), so a long message never
    /// widens the window. When `grow` is set and the window is smaller than that
    /// now, it grows.
    fn fit_min_size(&self, grow: bool) {
        let unbounded = Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        };
        let desired = |row: &Grid| -> (f64, f64) {
            let Ok(element) = row.cast::<IUIElement>() else {
                return (0.0, 0.0);
            };
            let _ = element.Measure(unbounded);
            let size = element.DesiredSize().unwrap_or_default();
            // The next layout pass measures the row again at the width that
            // the window gives it.
            let _ = element.InvalidateMeasure();
            (f64::from(size.width), f64::from(size.height))
        };
        let (font_w, font_h) = desired(&self.font_row);
        let (preview_w, preview_h) = desired(&self.preview_row);
        let (_, status_h) = desired(&self.status_row);
        let menu_h = self
            .menus
            .borrow()
            .as_ref()
            .and_then(|m| m.bar.cast::<IUIElement>().ok())
            .map_or(0.0, |bar| {
                let _ = bar.Measure(unbounded);
                let height = bar.DesiredSize().map_or(0.0, |s| f64::from(s.height));
                let _ = bar.InvalidateMeasure();
                height
            });
        let strip = if self.place.is_column() {
            0.0
        } else {
            PREVIEW_HEIGHT + 8.0
        };
        let width = font_w.max(preview_w) + self.place.room();
        let height = menu_h
            + font_h
            + preview_h
            + strip
            + crate::glyph_grid::CELL_HEIGHT
            + MIN_GLYPHS_ROOM
            + status_h;
        let Ok(app_window) = self.window.cast::<IWindow2>().and_then(|w| w.AppWindow()) else {
            return;
        };
        let xaml_root = self.root.cast::<IUIElement>().and_then(|r| r.XamlRoot());
        let scale = xaml_root
            .as_ref()
            .ok()
            .and_then(|r| r.RasterizationScale().ok())
            .unwrap_or(1.0);
        // The window's frame (its border and title bar) comes on top of
        // the content: the window's size less the content's.
        let outer = app_window.Size().unwrap_or_default();
        let client = xaml_root
            .as_ref()
            .ok()
            .and_then(|r| r.Size().ok())
            .unwrap_or_default();
        // Before the window is laid out its content has no size, and the
        // whole window would count as frame.
        if client.width <= 0.0 || client.height <= 0.0 {
            return;
        }
        let frame_w = (f64::from(outer.width) - f64::from(client.width) * scale).max(0.0);
        let frame_h = (f64::from(outer.height) - f64::from(client.height) * scale).max(0.0);
        let min_w = (width * scale + frame_w).ceil() as i32;
        let min_h = (height * scale + frame_h).ceil() as i32;
        if self.min_size.replace((min_w, min_h)) != (min_w, min_h) {
            crate::log::line(&format!(
                "the window is at least {min_w} by {min_h} px (rows {width:.0} wide with the pane's {:.0}; the window is {} by {})",
                self.place.room(),
                outer.width,
                outer.height
            ));
        }
        if let Ok(presenter) = app_window
            .Presenter()
            .and_then(|p| p.cast::<IOverlappedPresenter3>())
        {
            let _ = presenter.SetPreferredMinimumWidth(Some(min_w));
            let _ = presenter.SetPreferredMinimumHeight(Some(min_h));
        }
        if grow && (outer.width < min_w || outer.height < min_h) {
            let grown = app_window.Resize(SizeInt32 {
                width: outer.width.max(min_w),
                height: outer.height.max(min_h),
            });
            crate::log::line(&format!(
                "the window grows to hold its rows and the pane: {grown:?}"
            ));
        }
    }

    /// The preview's features and language for the open font.
    fn preview_features_on(&self) -> PreviewFeatures {
        self.shown_font()
            .and_then(|file| self.preview_features.borrow().get(&file).cloned())
            .unwrap_or_default()
    }

    /// The Features button's caption for the open font.
    fn features_title(&self) -> String {
        let (on, language) = self.preview_features_on();
        ids::preview_features_title(&on, language.as_deref())
    }

    /// Change the open font's preview features and language, then lay the
    /// line out again.
    fn edit_preview_features(&self, edit: impl FnOnce(&mut PreviewFeatures)) {
        let Some(file) = self.shown_font() else {
            return;
        };
        edit(self.preview_features.borrow_mut().entry(file).or_default());
        self.update_preview();
    }

    /// The Features button: open the list, filled from the font as it is
    /// now, or close it when it is open.
    fn toggle_features(self: &Rc<Self>) {
        let Ok(flyout) = self.features_flyout.cast::<IFlyoutBase>() else {
            return;
        };
        if self.features_open.get() {
            // The list says that it closed only later. A press that comes
            // first waits for that, and then opens it again.
            self.features_open.set(false);
            self.features_closing.set(true);
            let _ = flyout.Hide();
            return;
        }
        if self.features_closing.get() {
            self.features_reopen.set(true);
            return;
        }
        // The click that reached the button already closed the list.
        if self
            .features_closed_at
            .take()
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(300))
        {
            return;
        }
        if let Err(e) = self.fill_features() {
            crate::log::line(&format!("the preview's features could not be listed: {e}"));
            return;
        }
        self.features_open.set(true);
        let _ = flyout.ShowAt(&self.features);
    }

    /// Fill the list: a check box per feature that the font has alternates
    /// under, a language list when the font has a language's own forms,
    /// and Add Standard Features…. While the font has no alternates, the
    /// list says so.
    fn fill_features(self: &Rc<Self>) -> Result<()> {
        let all = self
            .of_font(loveletter_font::alternates::features)
            .unwrap_or_default();
        // `locl` follows the language of the text, not a switch, so its
        // languages go in a list of their own.
        let locl = loveletter_font::AlternateFeature::Locl.tag();
        let languages: Vec<String> = all
            .iter()
            .filter(|f| f.tag == locl)
            .filter_map(|f| f.language.clone())
            .collect();
        let summaries: Vec<_> = all.into_iter().filter(|f| f.tag != locl).collect();
        let (on, language) = self.preview_features_on();
        let mut rows = String::new();
        if summaries.is_empty() && languages.is_empty() {
            rows.push_str(
                "  <TextBlock x:Name=\"Empty\" TextWrapping=\"Wrap\" MaxWidth=\"280\"/>\n",
            );
        }
        for i in 0..summaries.len() {
            rows.push_str(&format!("  <CheckBox x:Name=\"Feature{i}\"/>\n"));
        }
        if !languages.is_empty() {
            rows.push_str("  <TextBlock x:Name=\"LanguageCaption\"/>\n  <ComboBox x:Name=\"Language\" MinWidth=\"220\"/>\n");
        }
        let list: StackPanel = crate::markup::load(&format!(
            r#"<StackPanel {namespaces} Spacing="6" MinWidth="240">
{rows}  <Button x:Name="AddFeatures" Margin="0,4,0,0"/>
</StackPanel>"#,
            namespaces = crate::markup::NAMESPACES
        ))?;
        if summaries.is_empty() && languages.is_empty() {
            let empty: TextBlock = crate::markup::find(&list, "Empty")?;
            identify(&empty, ids::PREVIEW_FEATURES_EMPTY)?;
            empty.SetText(tr!(
                "No alternates yet. Make Alternate\u{2026} in the main menu adds one."
            ))?;
        }
        for (i, summary) in summaries.iter().enumerate() {
            let Ok(feature) = loveletter_font::AlternateFeature::parse(&summary.tag) else {
                continue;
            };
            let check: CheckBox = crate::markup::find(&list, &format!("Feature{i}"))?;
            let caption = format!("{} ({})", ids::feature_display_name(summary), summary.tag);
            crate::identify::identify_named(&check, &ids::preview_feature(&summary.tag), &caption)?;
            check
                .cast::<IContentControl>()?
                .SetContent(&PropertyValue::CreateString(&caption)?)?;
            check
                .cast::<IToggleButton>()?
                .SetIsChecked(Some(on.contains(&feature)))?;
            let weak = Rc::downgrade(self);
            let ticked = check.clone();
            check
                .cast::<IButtonBase>()?
                .Click(move |_, _| {
                    let checked = ticked
                        .cast::<IToggleButton>()
                        .and_then(|t| t.IsChecked())
                        .unwrap_or(false);
                    if let Some(shell) = weak.upgrade() {
                        shell.set_preview_feature(feature, checked);
                    }
                })?
                .forget();
        }
        if !languages.is_empty() {
            crate::markup::find::<_, TextBlock>(&list, "LanguageCaption")?
                .SetText(tr!("Language"))?;
            let popup: ComboBox = crate::markup::find(&list, "Language")?;
            crate::identify::identify_named(&popup, ids::PREVIEW_LANGUAGE, tr!("Language"))?;
            AutomationProperties::SetHelpText(&popup, tr!("Language of the preview text"))?;
            let items = popup.cast::<IItemsControl>()?.Items()?;
            items.Append(&PropertyValue::CreateString(ids::preview_language_none())?)?;
            for l in &languages {
                items.Append(&PropertyValue::CreateString(&ids::locale_title(l))?)?;
            }
            let selected = language
                .as_ref()
                .and_then(|l| languages.iter().position(|x| x == l))
                .map_or(0, |i| i + 1);
            popup
                .cast::<ISelector>()?
                .SetSelectedIndex(i32::try_from(selected).unwrap_or(0))?;
            let weak = Rc::downgrade(self);
            let chosen = popup.clone();
            popup
                .cast::<ISelector>()?
                .SelectionChanged(move |_, _| {
                    let index = chosen
                        .cast::<ISelector>()
                        .and_then(|s| s.SelectedIndex())
                        .unwrap_or(0);
                    let language = usize::try_from(index)
                        .ok()
                        .and_then(|i| i.checked_sub(1))
                        .and_then(|i| languages.get(i).cloned());
                    if let Some(shell) = weak.upgrade() {
                        shell.edit_preview_features(|(_, l)| *l = language);
                    }
                })?
                .forget();
        }
        // Standard features that the font's own glyphs can give, one press
        // away.
        let add: Button = crate::markup::find(&list, "AddFeatures")?;
        let caption = tr!("Add Standard Features\u{2026}");
        crate::identify::identify_named(&add, ids::PREVIEW_ADD_FEATURES, caption)?;
        add.cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        let flyout = self.features_flyout.clone();
        add.cast::<IButtonBase>()?
            .Click(move |_, _| {
                if let Ok(flyout) = flyout.cast::<IFlyoutBase>() {
                    let _ = flyout.Hide();
                }
                crate::add_features::show();
            })?
            .forget();
        let pane = crate::picture::pane(
            ids::PREVIEW_FEATURES_POPOVER,
            tr!("Alternates in the preview"),
            &list.cast::<UIElement>()?,
        )?;
        self.features_host
            .cast::<IContentControl>()?
            .SetContent(&pane)
    }

    /// A feature's check box: lay the preview out with its alternates on or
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

    /// The master that the preview's chooser shows.
    fn selected_master(&self) -> String {
        let index = self
            .preview_master
            .cast::<ISelector>()
            .and_then(|s| s.SelectedIndex())
            .unwrap_or(0);
        usize::try_from(index)
            .ok()
            .and_then(|i| self.master_names.borrow().get(i).cloned())
            .unwrap_or_else(|| ids::PREVIEW_DEFAULT_MASTER.to_owned())
    }

    /// Make the chooser list the font's own style and every master. The
    /// chosen one stays chosen while it exists.
    /// One slider for each axis of the open font, as the editor keeps its
    /// own. The same axes keep their sliders and the point that they show.
    fn rebuild_preview_axes(&self) -> Result<()> {
        let axes: Vec<loveletter_font::Axis> = self
            .session
            .borrow()
            .as_ref()
            .map(|s| s.font().axes.clone())
            .unwrap_or_default();
        let mut wanted: Vec<String> = axes.iter().map(|a| a.name.clone()).collect();
        wanted.sort();
        let held: Vec<String> = self.preview_location.borrow().keys().cloned().collect();
        let children = self.preview_axes.cast::<IPanel>()?.Children()?;
        if children.Size()? as usize == axes.len() && held == wanted {
            return Ok(());
        }
        self.preview_axes_filling.set(true);
        let built = (|| -> Result<()> {
            children.Clear()?;
            let mut location = std::collections::BTreeMap::new();
            for axis in &axes {
                let at = self
                    .preview_location
                    .borrow()
                    .get(&axis.name)
                    .copied()
                    .unwrap_or(axis.default)
                    .clamp(axis.minimum, axis.maximum);
                location.insert(axis.name.clone(), at);
                let slider: Slider = crate::markup::load(&format!(
                    r#"<Slider {namespaces} Width="140" Minimum="{min}" Maximum="{max}" StepFrequency="1" Header="{name}"/>"#,
                    namespaces = crate::markup::NAMESPACES,
                    min = axis.minimum,
                    max = axis.maximum,
                    name = axis.name.replace('&', "&amp;").replace('"', "&quot;"),
                ))?;
                identify_named(&slider, &ids::preview_axis(&axis.name), &axis.name)?;
                slider.cast::<IRangeBase>()?.SetValue(at)?;
                let name = axis.name.clone();
                slider
                    .cast::<IRangeBase>()?
                    .ValueChanged(move |_, args| {
                        let (Some(shell), Some(args)) = (Shell::current(), args.as_ref()) else {
                            return;
                        };
                        if shell.preview_axes_filling.get() {
                            return;
                        }
                        let Ok(value) = args.NewValue() else {
                            return;
                        };
                        shell
                            .preview_location
                            .borrow_mut()
                            .insert(name.clone(), value);
                        shell.preview_axes_touched.set(true);
                        shell.update_preview();
                    })?
                    .forget();
                children.Append(&slider)?;
            }
            *self.preview_location.borrow_mut() = location;
            Ok(())
        })();
        self.preview_axes_filling.set(false);
        built
    }

    fn rebuild_master_names(&self) -> Result<()> {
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
        if *self.master_names.borrow() == wanted {
            return Ok(());
        }
        let selected = self.selected_master();
        self.master_filling.set(true);
        let filled = (|| -> Result<()> {
            let items = self.preview_master.cast::<IItemsControl>()?.Items()?;
            items.Clear()?;
            for name in &wanted {
                items.Append(&PropertyValue::CreateString(name)?)?;
            }
            let index = wanted.iter().position(|n| *n == selected).unwrap_or(0);
            *self.master_names.borrow_mut() = wanted;
            self.preview_master
                .cast::<ISelector>()?
                .SetSelectedIndex(i32::try_from(index).unwrap_or(0))
        })();
        self.master_filling.set(false);
        filled
    }

    /// The axes, one to a line, and the list of axes and masters, as the
    /// Masters sheet and the CLI spell them.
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

    /// Set Axes in the Masters sheet: the axes that the field holds, one to
    /// a line, as `font set-axes` sets them.
    pub fn masters_set_axes(&self, text: &str) -> std::result::Result<(), String> {
        let mut axes = Vec::new();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let Some((name, tag, minimum, default, maximum)) = ids::parse_axis_line(line) else {
                return Err(loveletter_ui_text::trf!(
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
        self.op_execute(
            loveletter_font::Op::SetAxes { axes },
            tr!("Could not set the axes"),
        )
    }

    /// Set Master in the Masters sheet: a master with the font's style and
    /// a pen width of its own, as `font set-master` sets it.
    pub fn master_set(
        &self,
        name: &str,
        location: &str,
        pen_width: &str,
    ) -> std::result::Result<(), String> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(tr!("Give the master a name, like Bold.").to_owned());
        }
        let Some(location) = ids::parse_location_line(location) else {
            return Err(tr!("Write the location as axis and value, like `Weight 700`.").to_owned());
        };
        let Ok(width) = pen_width.trim().parse::<f64>() else {
            return Err(tr!("Write the pen width as a number, like 130.").to_owned());
        };
        let style = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Err(tr!("Open or create a font first.").to_owned());
            };
            let mut style = session.font().style.clone();
            style.pen.width = width;
            style
        };
        let master = loveletter_font::Master {
            name,
            location: location.into_iter().collect(),
            style,
        };
        self.op_execute(
            loveletter_font::Op::SetMaster { master },
            tr!("Could not set the master"),
        )
    }

    /// Remove Master in the Masters sheet, as `font remove-master` does.
    pub fn master_remove(&self, name: &str) -> std::result::Result<(), String> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(tr!("Name the master to remove.").to_owned());
        }
        self.op_execute(
            loveletter_font::Op::RemoveMaster { name },
            tr!("Could not remove the master"),
        )
    }

    /// Caption Undo and Redo with the change that each takes back or redoes.
    fn update_history_items(&self) -> Result<()> {
        let (undo, redo) = {
            let guard = self.session.borrow();
            guard
                .as_ref()
                .and_then(|s| s.next_undo_redo().ok())
                .unwrap_or((None, None))
        };
        self.undo_target.set(undo.as_ref().map(|e| e.id));
        self.redo_target.set(redo.as_ref().map(|e| e.id));
        let menus = self.menus.borrow();
        let Some(menus) = menus.as_ref() else {
            return Ok(());
        };
        menus.undo.SetText(&ids::undo_caption(
            undo.as_ref().map(|e| e.summary.as_str()),
        ))?;
        menus.redo.SetText(&ids::redo_caption(
            redo.as_ref().map(|e| e.summary.as_str()),
        ))?;
        enable(&menus.undo, undo.is_some())?;
        enable(&menus.redo, redo.is_some())
    }

    /// File › Open Recent: the fonts opened lately, most recent first, and
    /// Clear List.
    fn rebuild_recent(&self) -> Result<()> {
        let menus = self.menus.borrow();
        let Some(menus) = menus.as_ref() else {
            return Ok(());
        };
        let items = menus.recent.Items()?;
        items.Clear()?;
        let weak = SHELL.with(|s| s.borrow().as_ref().map(Rc::downgrade));
        for (i, path) in RecentFonts::load().fonts.iter().enumerate() {
            let path = path.clone();
            let weak = weak.clone();
            menus::item(
                &items,
                &path.display().to_string(),
                &ids::recent_item(i),
                move || {
                    if let Some(shell) = weak.as_ref().and_then(|w| w.upgrade()) {
                        shell.open_path(&path);
                    }
                },
            )?;
        }
        items.Append(&MenuFlyoutSeparator::new()?)?;
        let weak = weak.clone();
        menus::item(
            &items,
            tr!("Clear List"),
            ids::MENU_CLEAR_RECENT,
            move || {
                let _ = RecentFonts::update(|r| r.clear());
                if let Some(shell) = weak.as_ref().and_then(|w| w.upgrade()) {
                    let _ = shell.rebuild_recent();
                }
            },
        )?;
        Ok(())
    }

    /// Work out whether the font is done, off the main thread, as `font
    /// score` does; the tick shows the first line when it arrives.
    fn queue_score(&self) {
        if self.score_pending.borrow().is_some() {
            self.score_dirty.set(true);
            return;
        }
        let job = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                let _ = self.score.set_text("");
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
        if !self.scored_once.get() {
            let _ = self.score.set_text(ids::score_pending());
        }
    }

    /// The tick's part of the score: show the line when it arrives.
    fn poll_score(&self) {
        let result = match self.score_pending.borrow().as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some(Err(loveletter_font::Error::new(
                        loveletter_font::ErrorCode::Internal,
                        tr!("the score stopped without a result"),
                    )))
                }
            },
            None => None,
        };
        let Some(result) = result else {
            return;
        };
        *self.score_pending.borrow_mut() = None;
        match result {
            Ok(score) => {
                let _ = self.score.set_text(&score.line);
                self.scored_once.set(true);
            }
            Err(e) => {
                let _ = self.score.set_text(&format!(
                    "{}: {}",
                    tr!("Could not score the font"),
                    loveletter_ui_text::message(&e.message)
                ));
            }
        }
        if self.score_dirty.get() {
            self.queue_score();
        }
    }

    /// Every half second: take in the changes that other processes made,
    /// the score that arrived, and the language that the settings file says.
    fn start_tick(self: &Rc<Self>) -> Result<()> {
        let queue = DispatcherQueue::GetForCurrentThread()?;
        let timer = queue.CreateTimer()?;
        timer.SetInterval(TimeSpan {
            duration: TICK_MS * 10_000,
        })?;
        timer.SetIsRepeating(true)?;
        let weak = Rc::downgrade(self);
        timer
            .Tick(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    shell.tick();
                }
            })?
            .forget();
        timer.Start()?;
        *self.tick.borrow_mut() = Some(timer);
        Ok(())
    }

    fn tick(&self) {
        let began = std::time::Instant::now();
        // A tick that comes late means that the window's thread was held
        // elsewhere: in a handler, or in a wait. The log says so, since
        // nothing else would (item 360: the x86_64 app stopped answering
        // during a reading, and its log ended when the window opened).
        if let Some(last) = self.last_tick.replace(Some(began)) {
            let gap = began.duration_since(last);
            if gap > LATE_TICK {
                crate::log::line(&format!(
                    "the window's thread ran no tick for {:.1} s",
                    gap.as_secs_f64()
                ));
            }
        }
        let mut slow: Vec<String> = Vec::new();
        let mut part = |name: &str, work: &mut dyn FnMut()| {
            let started = std::time::Instant::now();
            work();
            let took = started.elapsed();
            if took > SLOW_PART {
                slow.push(format!("{name} {:.2} s", took.as_secs_f64()));
            }
        };
        part("score", &mut || self.poll_score());
        part("editor", &mut crate::editor::poll);
        part("language", &mut || self.follow_language());
        // A history step that found the font held is made once it is free.
        if let Some((undo, id)) = self.waiting_step.get() {
            part("history step", &mut || self.step_history(undo, id));
        }
        // Long work: how far each piece got, and what came of it.
        part("jobs", &mut || self.poll_jobs());
        part("waiting actions", &mut || self.run_waiting_actions());
        part("check", &mut || self.poll_check());
        if self.features_reopen_due.replace(false)
            && let Some(shell) = Shell::current()
        {
            part("features", &mut || shell.toggle_features());
        }
        if let Some(view) = self.join_check_view() {
            part("join check", &mut || view.poll());
        }
        if let Some(view) = self.proof_view() {
            part("proof", &mut || view.poll());
        }
        // A command that the sheet runs: how far it got, and its reply.
        let sheet = self.command_sheet.borrow().clone();
        if let Some(sheet) = sheet {
            part("command sheet", &mut || sheet.poll());
        }
        part("reload", &mut || self.reload_now());
        let took = began.elapsed();
        if took > SLOW_TICK {
            crate::log::line(&format!(
                "a tick took {:.1} s: {}",
                took.as_secs_f64(),
                slow.join(", ")
            ));
        }
    }

    /// Take in what changed in the font's files since the last look: a
    /// change by another process, or by a command that the sheet ran.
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
                // `font remove-style`): the first style is shown instead.
                let left = self
                    .session
                    .borrow()
                    .as_ref()
                    .filter(|s| !s.listed())
                    .and_then(|s| Some((s.store().designspace_path()?.to_path_buf(), s.style())));
                let reopened = left.and_then(|(path, style)| {
                    let session = FamilySession::open(&path, None, ACTOR).ok()?;
                    Some((session, style))
                });
                match reopened {
                    Some((session, style)) => {
                        self.replace_session(session);
                        self.refresh();
                        let _ = self
                            .last_change
                            .set_text(&loveletter_ui_text::trf!("Removed the style {}", style));
                    }
                    None => {
                        let _ = self
                            .status
                            .set_text(&plain_error(tr!("Could not reload the font"), &e));
                    }
                }
            }
        }
    }

    /// Speak the language that the settings and the system say, as the
    /// other apps do: every caption follows, and Settings shows the choice.
    pub fn follow_language(&self) {
        let setting = loveletter_font::Settings::load().language;
        let wanted = crate::app::language_in_effect();
        let changed_language = wanted != loveletter_ui_text::language();
        let changed_setting = setting != self.language_setting.get();
        if !changed_language && !changed_setting {
            return;
        }
        self.language_setting.set(setting);
        if changed_language {
            loveletter_ui_text::set_language(wanted);
            self.captions.apply_all();
            self.refresh();
        }
        if let Some(settings) = self.settings.borrow().as_ref() {
            let _ = settings.refill();
        }
    }

    /// Whether the Settings page is filling its list, so that the filling
    /// is not taken for a choice.
    pub fn settings_filling(&self) -> bool {
        self.settings
            .borrow()
            .as_ref()
            .is_some_and(SettingsPage::filling)
    }

    /// File › Settings…: the Settings page over the window's content.
    pub fn open_settings(&self) {
        let _ = self.show_settings(true);
    }

    /// Back on the Settings page.
    pub fn close_settings(&self) {
        let _ = self.show_settings(false);
    }

    fn show_settings(&self, shown: bool) -> Result<()> {
        let settings = self.settings.borrow();
        let Some(settings) = settings.as_ref() else {
            return Ok(());
        };
        if shown {
            settings.show()?;
        } else {
            settings.hide()?;
        }
        // While the page shows, the content under it is out of the
        // keyboard's reach. It stays in the tree, where the tests read it.
        self.main.cast::<IControl>()?.SetIsEnabled(!shown)
    }

    /// The window, for a handler that has only a borrowed shell.
    pub fn current() -> Option<Rc<Shell>> {
        SHELL.with(|s| s.try_borrow().ok().and_then(|s| s.clone()))
    }

    /// Where a dialog of this window is shown.
    /// What the editor's family controls show for `glyph`: whether the
    /// family has more than one style, whether this style draws the glyph
    /// its own way, and whether edits go to this style only.
    pub fn family_state(&self, glyph: &str) -> (bool, bool, bool) {
        let guard = self.session.borrow();
        let Some(session) = guard.as_ref() else {
            return (false, false, false);
        };
        (
            session.styles().len() > 1,
            session.overridden().contains(glyph),
            session.only(),
        )
    }

    /// This style only: one scope for every edit, which the window follows.
    pub fn set_scope_only(&self, only: bool) {
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.set_only(only);
        }
        self.refresh();
    }

    /// Match Family: draw `glyph` the family's way again in the open style,
    /// as `glyph match-family` does; this style alone.
    pub fn match_family(&self, glyph: &str) -> std::result::Result<(), String> {
        let failed = tr!("Could not change the glyph");
        let op = {
            let guard = self.session.borrow();
            let Some(session) = guard.as_ref() else {
                return Err(tr!("Open or create a font first.").to_owned());
            };
            let Some(first) = session.first_style() else {
                return Err(plain_error(
                    failed,
                    &loveletter_font::Error::new(
                        loveletter_font::ErrorCode::Validation,
                        "say which style to bring back to the family",
                    ),
                ));
            };
            loveletter_font::family::match_family(&first, session.font(), glyph)
                .map_err(|e| plain_error(failed, &e))?
        };
        // The open style alone takes the family's drawing back.
        let only = self.session.borrow().as_ref().is_some_and(|s| s.only());
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.set_only(true);
        }
        let done = self.op_execute(op, failed);
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.set_only(only);
        }
        self.refresh();
        done
    }

    /// The window's handle, which Windows' print dialog asks for. A
    /// top-level window's id is its handle.
    pub fn window_handle(&self) -> Option<isize> {
        let id = self
            .window
            .cast::<IWindow2>()
            .ok()?
            .AppWindow()
            .ok()?
            .Id()
            .ok()?;
        isize::try_from(id.value).ok()
    }

    pub fn xaml_root(&self) -> Result<XamlRoot> {
        self.root.cast::<IUIElement>()?.XamlRoot()
    }

    /// The glyph that the field at the top right names. With no name
    /// there, the status line says what to do.
    pub fn field_glyph_name(&self) -> Option<String> {
        let name = self
            .editor_field
            .Text()
            .map(|t| t.to_string().trim().to_owned())
            .unwrap_or_default();
        if name.is_empty() {
            let _ = self.status.set_text(tr!(
                "Type a glyph name first, or click a glyph in the grid."
            ));
            return None;
        }
        Some(name)
    }

    /// Make one change to the font, as one entry of its history, and show
    /// the font as it is after it. A change that the font refuses comes
    /// back in plain words, after `failed`.
    pub fn op_execute(
        &self,
        op: loveletter_font::Op,
        failed: &str,
    ) -> std::result::Result<(), String> {
        if !self.has_font() {
            return Err(tr!("Open or create a font first.").to_owned());
        }
        // Another process holds the font (an agent in the middle of a save),
        // or an earlier change of this window waits its turn: the change
        // waits too, off the main thread, so that the window keeps
        // answering. It is written once the font is free, after the changes
        // made before it. Meanwhile the status line says that the font is
        // held.
        if self.font_is_held() || crate::long_work::writes_waiting() {
            self.held_changes.set(self.held_changes.get() + 1);
            self.set_status(&ids::waiting_for_another_process_line());
            let failed = failed.to_owned();
            crate::long_work::later(
                self,
                move |session| {
                    session.execute(op)?;
                    Ok((session.take_carry(), session.take_only()))
                },
                move |shell, outcome| {
                    shell
                        .held_changes
                        .set(shell.held_changes.get().saturating_sub(1));
                    match outcome {
                        Ok((carry, only)) => {
                            shell.record_carry(carry, only);
                            shell.refresh();
                            shell.show_carry();
                        }
                        Err(e) => {
                            shell.refresh();
                            shell.set_status(&plain_error(&failed, &e));
                        }
                    }
                },
            );
            return Ok(());
        }
        let (done, change, rekern) = {
            let mut guard = self.session.borrow_mut();
            let Some(session) = guard.as_mut() else {
                return Err(tr!("Open or create a font first.").to_owned());
            };
            let before = session.cursor();
            let done = session.execute(op).map(|_| ());
            (
                done,
                session.change_since(before).ok().flatten(),
                (session.last_rekern(), session.kerning_waited()),
            )
        };
        match done {
            Ok(()) => {
                if let Some(change) = change {
                    self.show_change(&change);
                }
                self.refresh();
                self.show_carry();
                self.show_rekerned(rekern.0, rekern.1);
                Ok(())
            }
            Err(e) => Err(plain_error(failed, &e)),
        }
    }

    /// Whether another process holds the font now, for the moment of its
    /// save. The probe takes the lock without waiting and lets it go at once.
    fn font_is_held(&self) -> bool {
        self.session
            .borrow()
            .as_ref()
            .is_some_and(|s| loveletter_font::hold_against_edits(s.store().root()).is_none())
    }

    /// After an edit, say on the last-change line where it went besides
    /// this style: the styles that it reached and the drawings that they
    /// kept, or that it stayed in this style under This style only.
    fn show_carry(&self) {
        let (carry, kept_here) = {
            let mut guard = self.session.borrow_mut();
            let Some(session) = guard.as_mut() else {
                return;
            };
            let carry = session.take_carry();
            let kept_here = (session.take_only() && session.styles().len() > 1)
                .then(|| ids::only_line(&session.style()));
            (carry, kept_here)
        };
        let line = if carry.is_empty() {
            kept_here
        } else {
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
        };
        if let Some(line) = line {
            let shown = self.last_change.text();
            let _ = self.last_change.set_text(&if shown.is_empty() {
                line
            } else {
                format!("{shown}; {line}")
            });
        }
    }

    /// The hand pair's change, as `kern set` makes it, built from the font
    /// as it is now. A refusal comes back as a sentence.
    fn hand_pair_op(
        session: &FamilySession,
        left: &str,
        right: &str,
        value: f64,
        failed: &str,
    ) -> std::result::Result<loveletter_font::Op, String> {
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
            _ => loveletter_font::Op::Batch {
                label: Some(format!("kern {left} {right} = {value}")),
                ops,
            },
        })
    }

    /// Set Kern Pair: set the hand pair as `kern set` does, and name the
    /// pairs that the voice kerned again with it, with the history entry
    /// of the change, for Keep Only This Pair.
    pub fn set_hand_pair(
        &self,
        left: &str,
        right: &str,
        value: f64,
        failed: &str,
    ) -> std::result::Result<(Vec<loveletter_font::KernMove>, Option<u64>), String> {
        let (outcome, change) = {
            let mut guard = self.session.borrow_mut();
            let Some(session) = guard.as_mut() else {
                return Err(tr!("Open or create a font first.").to_owned());
            };
            let before = session.cursor();
            let op = Self::hand_pair_op(session, left, right, value, failed)?;
            let outcome = session.execute(op).and_then(|_| {
                let moved = session.last_rekern_pairs().to_vec();
                let id = session.next_undo_redo()?.0.map(|entry| entry.id);
                Ok((moved, id))
            });
            (outcome, session.change_since(before).ok().flatten())
        };
        if let Some(change) = change {
            self.show_change(&change);
        }
        self.refresh();
        outcome.map_err(|e| plain_error(failed, &e))
    }

    /// Keep Only This Pair: undo the hand pair's change (history entry
    /// `id`) with every pair that it kerned again, then set the pair again
    /// with the kerning left as it is, as `kern set --no-rekern` does.
    pub fn keep_only_hand_pair(
        &self,
        left: &str,
        right: &str,
        value: f64,
        id: u64,
        failed: &str,
    ) -> std::result::Result<(), String> {
        let (outcome, change) = {
            let mut guard = self.session.borrow_mut();
            let Some(session) = guard.as_mut() else {
                return Err(tr!("Open or create a font first.").to_owned());
            };
            let before = session.cursor();
            let outcome = session
                .undo(&[id])
                .map_err(|e| plain_error(failed, &e))
                .and_then(|_| Self::hand_pair_op(session, left, right, value, failed))
                .and_then(|op| {
                    session.set_rekern(false);
                    let outcome = session.execute(op);
                    session.set_rekern(true);
                    outcome.map(|_| ()).map_err(|e| plain_error(failed, &e))
                });
            (outcome, session.change_since(before).ok().flatten())
        };
        // Once the change is undone, the font has changed whatever came
        // next, so the window follows on every way out.
        if let Some(change) = change {
            self.show_change(&change);
        }
        self.refresh();
        outcome
    }

    /// Whether a font is open. Without one, the status line says what to
    /// do first.
    pub fn has_font(&self) -> bool {
        let open = self.session.borrow().is_some();
        if !open {
            let _ = self.status.set_text(tr!("Open or create a font first."));
        }
        open
    }

    /// Rename the open style's files to the style name of `info`, after
    /// making whatever else `info` changes as one change, and show the
    /// style under its new name. Nothing when the style keeps its name or
    /// no font is open.
    pub fn rename_family_style(
        &self,
        info: &loveletter_font::FontInfo,
    ) -> Option<loveletter_font::Result<()>> {
        let style = info.style_name.clone();
        let (ds, current, actor) = {
            let guard = self.session.borrow();
            let session = guard.as_ref()?;
            let current = session.font().info.clone();
            let ds = session
                .store()
                .style_rename_target(&current.style_name, &style)?;
            (ds, current, session.actor().to_owned())
        };
        let renamed = (|| -> loveletter_font::Result<()> {
            // What the sheet set besides the style's name is one change.
            let before_rename = loveletter_font::FontInfo {
                style_name: current.style_name.clone(),
                ..info.clone()
            };
            if before_rename != current
                && let Some(session) = self.session.borrow_mut().as_mut()
            {
                session.execute(loveletter_font::Op::SetInfo {
                    info: before_rename,
                })?;
            }
            // The files then move, and the window opens the style under
            // its new name.
            loveletter_format::UfoStore::rename_style(&ds, &current.style_name, &style, &actor)?;
            let session = FamilySession::open(&ds, Some(style.trim()), ACTOR)?;
            self.replace_session(session);
            Ok(())
        })();
        if renamed.is_ok() {
            self.refresh();
            self.set_last_change(&loveletter_ui_text::trf!(
                "Renamed the style {} to {}",
                current.style_name,
                style
            ));
        }
        Some(renamed)
    }

    /// Offer the Glyph menu's items that depend on the glyph that the field
    /// names: a form is offered for a Han part that lacks it.
    fn offer_for_field(&self) {
        let name = self
            .editor_field
            .Text()
            .map(|t| t.to_string().trim().to_owned())
            .unwrap_or_default();
        let (left, wide) = {
            let guard = self.session.borrow();
            guard.as_ref().map_or((false, false), |session| {
                let font = session.font();
                (
                    loveletter_font::reduced_forms::offers_left_form(font, &name),
                    loveletter_font::reduced_forms::offers_wide_form(font, &name),
                )
            })
        };
        // A ligature of letters can be drawn again from its letters; a
        // code ligature has its own drawing.
        let ligature = self
            .of_font(|font| {
                font.glyphs.get(&name).is_some_and(|g| {
                    g.ligature_of.len() >= 2 && !loveletter_font::code_ligatures::is_code_glyph(g)
                })
            })
            .unwrap_or(false);
        // Absorb needs corrections; Fit needs a baked outline.
        let (corrected, baked) = self
            .of_font(|font| {
                font.glyphs
                    .get(&name)
                    .map_or((false, false), |g| (!g.overrides.is_empty(), g.baked))
            })
            .unwrap_or((false, false));
        // Add Flourish needs a glyph that takes a flourish that it does not
        // have yet; Remove Flourish needs one that carries a flourish.
        let (takes_flourish, has_flourish) = self
            .of_font(|font| {
                (
                    loveletter_font::flourish::offered_kind(font, &name).is_some(),
                    loveletter_font::flourish::has_flourish(font, &name),
                )
            })
            .unwrap_or((false, false));
        if let Some(menus) = self.menus.borrow().as_ref() {
            let _ = enable(&menus.left_form, left);
            let _ = enable(&menus.wide_form, wide);
            let _ = enable(&menus.add_flourish, takes_flourish);
            let _ = enable(&menus.remove_flourish, has_flourish);
            let _ = enable(&menus.redraw_ligature, ligature);
            let _ = enable(&menus.absorb, corrected);
            let _ = enable(&menus.fit_skeleton, baked);
        }
    }

    /// The Notes sheet while it is up.
    pub fn history_view(&self) -> Option<Rc<crate::history::HistoryView>> {
        self.history.borrow().clone()
    }

    pub fn set_history_view(&self, view: Option<Rc<crate::history::HistoryView>>) {
        *self.history.borrow_mut() = view;
    }

    pub fn notes_view(&self) -> Option<Rc<crate::notes::NotesView>> {
        self.notes.borrow().clone()
    }

    pub fn set_notes_view(&self, view: Option<Rc<crate::notes::NotesView>>) {
        *self.notes.borrow_mut() = view;
    }

    /// What the field at the top of the window holds, trimmed.
    pub fn field_text(&self) -> String {
        self.editor_field
            .Text()
            .map(|t| t.to_string().trim().to_owned())
            .unwrap_or_default()
    }

    /// The preview's text.
    pub fn preview_text(&self) -> String {
        self.preview_text
            .Text()
            .map(|t| t.to_string())
            .unwrap_or_default()
    }

    /// The part of the preview's text that is selected, when a person
    /// chose part of it. All of it selected is not a choice of a part.
    pub fn preview_selection(&self) -> Option<String> {
        let selected = self.preview_text.SelectedText().ok()?;
        let selected = selected.trim();
        let whole = self.preview_text();
        (!selected.is_empty() && selected != whole.trim()).then(|| selected.to_owned())
    }

    /// The folder of the open font, where its history is kept.
    pub fn history_root(&self) -> Option<PathBuf> {
        self.session
            .borrow()
            .as_ref()
            .map(|s| s.store().root().to_owned())
    }

    /// The Proof sheet while it is up.
    pub fn proof_view(&self) -> Option<Rc<crate::proof::ProofView>> {
        self.proof.borrow().clone()
    }

    pub fn set_proof_view(&self, view: Option<Rc<crate::proof::ProofView>>) {
        *self.proof.borrow_mut() = view;
    }

    /// The Join Check sheet while it is up.
    pub fn join_check_view(&self) -> Option<Rc<crate::join_check::JoinCheckView>> {
        self.join_check.borrow().clone()
    }

    pub fn set_join_check_view(&self, view: Option<Rc<crate::join_check::JoinCheckView>>) {
        *self.join_check.borrow_mut() = view;
    }

    /// Scroll the grid to the glyph's cell, so that the glyph that a
    /// change was about is in view.
    pub fn reveal_in_grid(&self, name: &str) {
        let _ = self.grid.reveal(name, false);
    }

    /// Show the glyphs that a change added, from `first` on, at the top of
    /// the grid.
    pub fn reveal_group_in_grid(&self, first: &str) {
        let _ = self.grid.reveal(first, true);
    }

    /// Put `glyph` into the field at the top of the window.
    pub fn name_in_field(&self, glyph: &str) {
        let _ = self.editor_field.SetText(glyph);
    }

    /// Keep the Check window's list while the window is up.
    pub fn set_check_view(&self, view: Option<crate::check::CheckView>) {
        *self.check.borrow_mut() = view;
    }

    /// Review the font as it is now, off the main thread: a review of a
    /// whole font takes seconds.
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

    /// The tick: show the rows once they match the font as it is now.
    fn poll_check(&self) {
        let Some(rows) = self.check_job.borrow_mut().poll() else {
            return;
        };
        *self.check_rows.borrow_mut() = rows;
        if let Some(view) = self.check.borrow().as_ref() {
            view.set_rows(&self.check_rows_with_release());
            // Fix and Release Check say what they do until they end.
            if !self.check_busy.get() {
                view.set_checking(false);
            }
        }
    }

    /// The gate's rows, then the check's.
    fn check_rows_with_release(&self) -> Vec<loveletter_font::CheckRow> {
        let mut rows = self.release_rows.borrow().clone();
        rows.extend(self.check_rows.borrow().iter().cloned());
        rows
    }

    /// **Fix** in the Check window: run `font review --fix` through the
    /// loveletter command off the main thread, as an agent runs it. Each
    /// fix is a change of its own; the window takes them in as it takes
    /// in any agent's changes, and the list follows.
    pub fn check_fix(&self) {
        if self.check_busy.replace(true) {
            return;
        }
        if let Some(view) = self.check.borrow().as_ref() {
            view.set_fixing(true);
        }
        crate::long_work::aside(
            self,
            |place| place.review_fix(),
            |shell, run| {
                shell.check_busy.set(false);
                if let Some(view) = shell.check.borrow().as_ref() {
                    view.set_fixing(false);
                }
                shell.reload_now();
                match run {
                    Ok(run) => shell
                        .set_status(&ids::check_fixed_line(run.applied.len(), run.skipped.len())),
                    Err(e) => {
                        shell.set_status(&plain_error(tr!("Could not run the fixes"), &e));
                    }
                }
                shell.request_check();
            },
        );
    }

    /// **Release Check**: read the family as a foundry's gate reads it,
    /// through the loveletter command, off the main thread. Its findings
    /// go to the top of the list.
    pub fn check_release(&self) {
        if self.check_busy.replace(true) {
            return;
        }
        if let Some(view) = self.check.borrow().as_ref() {
            view.set_releasing(true);
        }
        crate::long_work::aside(
            self,
            |place| place.release_check(),
            |shell, run| {
                shell.check_busy.set(false);
                if let Some(view) = shell.check.borrow().as_ref() {
                    view.set_releasing(false);
                }
                match run {
                    Ok(run) => {
                        shell.set_status(&ids::release_check_line(
                            run.findings.len(),
                            run.styles.len(),
                        ));
                        *shell.release_rows.borrow_mut() = run.check_rows();
                        if let Some(view) = shell.check.borrow().as_ref() {
                            view.set_rows(&shell.check_rows_with_release());
                        }
                    }
                    Err(e) => {
                        shell.set_status(&plain_error(tr!("Could not run the release check"), &e))
                    }
                }
            },
        );
    }

    /// Tick the menu items that are states of the font. Auto Kern Vertical
    /// is offered only while the font is set vertically, and its tooltip
    /// says why it is grey otherwise.
    fn tick_states(&self, vertical: bool, proportional: bool) {
        if let Some(menus) = self.menus.borrow().as_ref() {
            let _ = menus.vertical_text.SetIsChecked(vertical);
            let _ = menus.proportional.SetIsChecked(proportional);
            let _ = enable(&menus.auto_kern_vertical, vertical);
            let tip = if vertical {
                ids::auto_kern_vertical_help()
            } else {
                ids::auto_kern_vertical_reason()
            };
            if let Ok(tip) = PropertyValue::CreateString(&tip) {
                let _ = ToolTipService::SetToolTip(&menus.auto_kern_vertical, &tip);
            }
        }
    }

    /// Follow a piece of long work from now on.
    pub fn follow_job(&self, job: Box<dyn crate::long_work::Job>) {
        self.jobs.borrow_mut().push(job);
    }

    /// Whether the long work with the dialog `sheet` runs now.
    pub fn job_runs(&self, sheet: &str) -> bool {
        self.jobs.borrow().iter().any(|job| job.sheet() == sheet)
    }

    /// Cancel in the dialog `sheet`: the work stops, unless it is writing.
    pub fn cancel_job(&self, sheet: &str) {
        // The job is taken out while it acts, since what it does reads
        // the window.
        let found = {
            let mut jobs = self.jobs.borrow_mut();
            jobs.iter()
                .position(|job| job.sheet() == sheet)
                .map(|i| jobs.remove(i))
        };
        if let Some(mut job) = found
            && !job.cancel(self)
        {
            self.jobs.borrow_mut().push(job);
        }
    }

    /// The tick's look at the long work.
    fn poll_jobs(&self) {
        let jobs = std::mem::take(&mut *self.jobs.borrow_mut());
        let mut running = Vec::new();
        for mut job in jobs {
            if !job.poll(self) {
                running.push(job);
            }
        }
        self.jobs.borrow_mut().extend(running);
    }

    /// The font that the window shows, as the place of its files.
    pub fn shown_font(&self) -> Option<PathBuf> {
        self.session
            .borrow()
            .as_ref()
            .map(|s| s.place().path().to_path_buf())
    }

    /// How far the window's session has followed the font's history.
    pub fn cursor(&self) -> Option<u64> {
        self.session.borrow().as_ref().map(|s| s.cursor())
    }

    /// Note what a write did in the family's other styles.
    pub fn record_carry(&self, carry: Vec<loveletter_format::StyleCarry>, only: bool) {
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.record_carry(carry, only);
        }
    }

    /// Show what the font aims at in the weight of its ideographs: One
    /// Pen is ticked under one pen, and says why when the style still
    /// keeps pen scales; Even the Colour is grey then, and says why.
    fn show_pen_policy(&self, one_pen: bool, scales_left: usize) {
        let menus = self.menus.borrow();
        let Some(menus) = menus.as_ref() else {
            return;
        };
        let _ = menus.one_pen.SetIsChecked(one_pen);
        let mixed = (scales_left > 0).then(|| ids::one_pen_mixed_reason(scales_left));
        let _ =
            AutomationProperties::SetHelpText(&menus.one_pen, mixed.as_deref().unwrap_or_default());
        let _ = menus
            .even_colour
            .cast::<IControl>()
            .and_then(|item| item.SetIsEnabled(!one_pen));
        let why = one_pen.then(ids::even_colour_reason);
        let _ = AutomationProperties::SetHelpText(
            &menus.even_colour,
            why.as_deref().unwrap_or_default(),
        );
    }

    /// The family that the open style belongs to: its designspace, the
    /// names of its styles, and the open one. Nothing for a lone UFO.
    pub fn family_now(&self) -> Option<(PathBuf, Vec<String>, String)> {
        let guard = self.session.borrow();
        let session = guard.as_ref()?;
        let path = session.store().designspace_path()?.to_path_buf();
        let styles = loveletter_format::UfoStore::family_styles(&path)
            .map(|s| s.into_iter().map(|s| s.name).collect())
            .unwrap_or_default();
        Some((path, styles, session.style().to_owned()))
    }

    /// Open the style `name` of the family at `path` (the first style when
    /// none is named) in place of the open one, and write `said` on the
    /// last-change line.
    pub fn open_family_style(&self, path: &Path, name: Option<&str>, said: &str) {
        match FamilySession::open(path, name, ACTOR) {
            Ok(session) => {
                self.replace_session(session);
                self.refresh();
                self.set_last_change(said);
            }
            Err(e) => self.set_status(&plain_error(tr!("Could not open the style"), &e)),
        }
    }

    /// A style was added: show it, and say so.
    pub fn show_added_style(&self, path: &Path, name: &str, weight: Option<u16>) {
        use loveletter_ui_text::trf;
        let said = match weight {
            Some(w) => trf!("Added the style {}, drawn at weight {}", name, w),
            None => trf!("Added the style {}", name),
        };
        self.open_family_style(path, Some(name), &said);
    }

    /// Write the status line.
    pub fn set_status(&self, text: &str) {
        let _ = self.status.set_text(text);
    }

    /// Write the last-change line: what a change of this window did.
    /// After a change, say on the last-change line what became of the
    /// kerning: how many pairs the voice kerned again, or that the kerning
    /// waits for Auto Kern, as the other two apps say it.
    pub fn show_rekerned(&self, pairs: usize, waited: bool) {
        if pairs == 0 && !waited {
            return;
        }
        let line = if waited {
            ids::kerning_waited_line()
        } else {
            ids::rekerned_line(pairs)
        };
        let current = self.last_change.text();
        let _ = self.last_change.set_text(&if current.is_empty() {
            line
        } else {
            format!("{current}; {line}")
        });
    }

    /// The family's other styles whose kerning does not follow their shapes,
    /// as the line after Auto Kern names them.
    pub fn other_styles_not_kerned(&self) -> String {
        let rows = self
            .of_session(|s| s.store().other_styles_kerning().ok())
            .flatten()
            .unwrap_or_default();
        ids::other_styles_not_kerned_line(&rows)
    }

    /// Add `line` to what the last-change line reads, after a semicolon.
    /// An empty `line` adds nothing.
    pub fn add_to_last_change(&self, line: &str) {
        if line.is_empty() {
            return;
        }
        let current = self.last_change.text();
        let _ = self.last_change.set_text(&if current.is_empty() {
            line.to_owned()
        } else {
            format!("{current}; {line}")
        });
    }

    /// The sides of `letter` and its relatives before a change to its
    /// spacing (see `relatives::Watch`).
    pub fn watch_relatives(&self, letter: &str) -> Option<loveletter_font::relatives::Watch> {
        self.of_font(|font| loveletter_font::relatives::Watch::before(font, letter))
    }

    /// Name on the last-change line the relatives that the change left
    /// behind, as `glyph set-sidebearings` names them in its reply. A change
    /// that waits for the font is not applied yet, so it names none.
    pub fn add_relatives_left_behind(&self, watch: Option<&loveletter_font::relatives::Watch>) {
        let Some(watch) = watch else {
            return;
        };
        let behind = self
            .of_font(|font| watch.left_behind(font))
            .unwrap_or_default();
        self.add_to_last_change(&ids::relatives_left_behind_line(&behind));
    }

    pub fn set_last_change(&self, text: &str) {
        let _ = self.last_change.set_text(text);
        // A change made off the main thread left its carry to the family's
        // other styles with the session: the line names it after the change.
        self.show_carry();
    }

    /// What `read` makes of the open font's session: its history, say.
    pub fn of_session<T>(&self, read: impl FnOnce(&FamilySession) -> T) -> Option<T> {
        let guard = self.session.borrow();
        Some(read(guard.as_ref()?))
    }

    /// What `read` makes of the open font.
    pub fn of_font<T>(&self, read: impl FnOnce(&loveletter_font::Font) -> T) -> Option<T> {
        let guard = self.session.borrow();
        Some(read(guard.as_ref()?.font()))
    }

    /// What `read` makes of the glyph `name` of the open font.
    pub fn of_glyph<T>(
        &self,
        name: &str,
        read: impl FnOnce(&loveletter_font::Glyph) -> T,
    ) -> Option<T> {
        let guard = self.session.borrow();
        guard.as_ref()?.font().glyph(name).ok().map(read)
    }

    /// Font › More Commands…: the command sheet over the window's content.
    pub fn more_commands(&self) {
        let Some(sheet) = self.command_sheet.borrow().clone() else {
            return;
        };
        if self.session.borrow().is_none() {
            let _ = self.status.set_text(tr!("Open or create a font first."));
            return;
        }
        let schema = match loveletter_format::command_schema() {
            Ok(schema) => schema,
            Err(e) => {
                let _ = self
                    .status
                    .set_text(&plain_error(tr!("Could not read the commands"), &e));
                return;
            }
        };
        let forms = ids::command_sheet::served_forms(&schema);
        let glyph = self
            .editor_field
            .Text()
            .map(|t| t.to_string().trim().to_owned())
            .unwrap_or_default();
        if sheet.open(forms, glyph).is_ok() {
            // While the page shows, the content under it is out of the
            // keyboard's reach. It stays in the tree, where the tests read it.
            let _ = self
                .main
                .cast::<IControl>()
                .and_then(|main| main.SetIsEnabled(false));
        }
    }

    /// The command sheet closed: the content is in reach again.
    pub fn command_sheet_closed(&self) {
        let _ = self
            .main
            .cast::<IControl>()
            .and_then(|main| main.SetIsEnabled(true));
    }

    /// Where the open font is, for a command that runs on it.
    pub fn place(&self) -> Option<loveletter_format::SessionPlace> {
        self.session.borrow().as_ref().map(FamilySession::place)
    }

    /// Ask for a file, and hand it to `fill` once the person chose one.
    /// The picker is the one that opens a file. A field that names a file
    /// to write or a folder takes its path typed, until the bindings hold
    /// the pickers for those.
    pub fn pick_file(&self, fill: impl FnOnce(PathBuf) + 'static) {
        *self.picked.borrow_mut() = Some(Fill(Box::new(fill)));
        if let Err(e) = self.show_file_picker() {
            crate::log::line(&format!("the file picker could not be shown: {e}"));
            self.picked.borrow_mut().take();
        }
    }

    /// Ask for a folder, and hand it to `fill` once the person chose one.
    pub fn pick_folder(&self, fill: impl FnOnce(PathBuf) + 'static) {
        *self.picked.borrow_mut() = Some(Fill(Box::new(fill)));
        if let Err(e) = self.show_folder_picker() {
            crate::log::line(&format!("the folder picker could not be shown: {e}"));
            self.picked.borrow_mut().take();
        }
    }

    /// Ask where to write a file, proposing `name`, and hand the path to
    /// `fill` once the person chose one.
    pub fn pick_save(&self, name: &str, fill: impl FnOnce(PathBuf) + 'static) {
        *self.picked.borrow_mut() = Some(Fill(Box::new(fill)));
        if let Err(e) = self.show_save_picker(name) {
            crate::log::line(&format!("the save picker could not be shown: {e}"));
            self.picked.borrow_mut().take();
        }
    }

    fn show_save_picker(&self, name: &str) -> Result<()> {
        let picker =
            FileSavePicker::CreateInstance(self.window.cast::<IWindow2>()?.AppWindow()?.Id()?)?;
        if !name.is_empty() {
            picker.SetSuggestedFileName(name)?;
        }
        // The kinds of file that the app writes; the picker needs at least
        // one, and the extension of the proposed name comes first.
        let kinds = picker.FileTypeChoices()?;
        let extension = std::path::Path::new(name)
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()));
        let mut offered: Vec<(&str, &str)> =
            vec![("TrueType", ".ttf"), ("WOFF2", ".woff2"), ("WOFF", ".woff")];
        if let Some(extension) = &extension
            && let Some(at) = offered.iter().position(|(_, e)| e == extension)
        {
            offered.swap(0, at);
        }
        for (title, extension) in offered {
            let list: windows_collections::IVector<HSTRING> = vec![HSTRING::from(extension)].into();
            kinds.Insert(&HSTRING::from(title), &list)?;
        }
        let queue = DispatcherQueue::GetForCurrentThread()?;
        picker.PickSaveFileAsync()?.when(move |picked| {
            // Cancel gives no file.
            let Ok(path) = picked.and_then(|file| file.Path()) else {
                return;
            };
            let path = PathBuf::from(path.to_string());
            let filling = DispatcherQueueHandler::new(move || {
                let shell = SHELL.with(|s| s.borrow().clone());
                if let Some(shell) = shell
                    && let Some(fill) = shell.picked.borrow_mut().take()
                {
                    (fill.0)(path.clone());
                }
            });
            if let Err(e) = queue.TryEnqueue(&filling) {
                crate::log::line(&format!("the chosen file could not be taken: {e}"));
            }
        })
    }

    /// File › Import Font…, once the import has written the new font: open
    /// it here, and say what was imported.
    pub fn imported_font(&self, imported: &loveletter_compile::ImportedTo) {
        self.open_path(&imported.designspace);
        self.set_last_change(&ids::imported_line(imported.glyphs, imported.pairs));
    }

    /// The open font's history as it stands now: the change on top, the
    /// change that Redo would make again, and the undo position. It is read
    /// from the ends of the history, so it costs nothing however long the
    /// history is.
    pub fn history_stamp(&self) -> Option<(Option<u64>, Option<u64>, u64)> {
        let guard = self.session.borrow();
        let session = guard.as_ref()?;
        let (undo, redo) = session.next_undo_redo().ok()?;
        Some((undo.map(|e| e.id), redo.map(|e| e.id), session.cursor()))
    }

    /// The template that the open font was made from.
    pub fn own_template(&self) -> Option<String> {
        self.of_font(|font| font.template.clone())
    }

    /// The open font's store and the font, for work that writes beside it
    /// off the main thread.
    pub fn store_and_font(&self) -> Option<(loveletter_format::UfoStore, loveletter_font::Font)> {
        self.reload_now();
        let guard = self.session.borrow();
        let session = guard.as_ref()?;
        Some((session.store().clone(), session.font().clone()))
    }

    /// What an export reads: the open font, the folder that it lives in
    /// and the source that it builds from.
    pub fn build_source(&self) -> Option<(loveletter_font::Font, PathBuf, PathBuf)> {
        // Never build a font that is older than the one on disk.
        self.reload_now();
        let guard = self.session.borrow();
        let session = guard.as_ref()?;
        Some((
            session.font().clone(),
            session.store().root().to_path_buf(),
            session.store().build_path().to_path_buf(),
        ))
    }

    fn show_folder_picker(&self) -> Result<()> {
        let picker =
            FolderPicker::CreateInstance(self.window.cast::<IWindow2>()?.AppWindow()?.Id()?)?;
        // The picker answers on a thread of its own; the answer comes back
        // through this thread's queue, as the file picker's does.
        let queue = DispatcherQueue::GetForCurrentThread()?;
        picker.PickSingleFolderAsync()?.when(move |picked| {
            // Cancel gives no folder.
            let Ok(path) = picked.and_then(|folder| folder.Path()) else {
                return;
            };
            let path = PathBuf::from(path.to_string());
            let filling = DispatcherQueueHandler::new(move || {
                let shell = SHELL.with(|s| s.borrow().clone());
                if let Some(shell) = shell
                    && let Some(fill) = shell.picked.borrow_mut().take()
                {
                    (fill.0)(path.clone());
                }
            });
            if let Err(e) = queue.TryEnqueue(&filling) {
                crate::log::line(&format!("the chosen folder could not be taken: {e}"));
            }
        })
    }

    fn show_file_picker(&self) -> Result<()> {
        let picker =
            FileOpenPicker::CreateInstance(self.window.cast::<IWindow2>()?.AppWindow()?.Id()?)?;
        picker.FileTypeFilter()?.Append(&HSTRING::from("*"))?;
        // The picker answers on a thread of its own, and the window belongs
        // to this one. So the answer comes back through this thread's queue.
        let queue = DispatcherQueue::GetForCurrentThread()?;
        picker.PickSingleFileAsync()?.when(move |picked| {
            // Cancel gives no file.
            let Ok(path) = picked.and_then(|file| file.Path()) else {
                return;
            };
            let path = PathBuf::from(path.to_string());
            let filling = DispatcherQueueHandler::new(move || {
                let shell = SHELL.with(|s| s.borrow().clone());
                if let Some(shell) = shell
                    && let Some(fill) = shell.picked.borrow_mut().take()
                {
                    (fill.0)(path.clone());
                }
            });
            if let Err(e) = queue.TryEnqueue(&filling) {
                crate::log::line(&format!("the chosen file could not be taken: {e}"));
            }
        })
    }

    /// Edit › Undo: take back the change that the item names.
    pub fn undo(&self) {
        if let Some(id) = self.undo_target.get() {
            self.step_history(true, id);
        }
    }

    /// Edit › Redo: do again the change that the item names.
    pub fn redo(&self) {
        if let Some(id) = self.redo_target.get() {
            self.step_history(false, id);
        }
    }

    /// Whether an undo or a redo of this window is on its way: made off the
    /// window's thread, or waiting for another process to let the font go
    /// (the status line then says so). Until it lands, the font that the
    /// window holds is the font before it, and Undo and Redo name the
    /// changes before it. Other long work (Redraw All Glyphs, a change that
    /// waits behind a hold) does not count: a change made meanwhile goes
    /// behind it in order (`op_execute`), and a sheet that only reads the
    /// font need not wait for it.
    fn changes_on_their_way(&self) -> bool {
        self.stepping.get() || self.waiting_step.get().is_some()
    }

    /// Run `action` now, or, while an undo or a redo is on its way,
    /// once the window has taken it in. A menu item acts on the font that
    /// the window holds, so an item chosen right after Undo would otherwise
    /// act on the font before the undo, and a second Undo would name the
    /// change that the first one is taking back. Actions that wait run in
    /// the order in which they came.
    pub fn when_settled(&self, action: impl FnOnce() + 'static) {
        let mut waiting = self.waiting_actions.borrow_mut();
        if waiting.0.is_empty() && !self.changes_on_their_way() {
            drop(waiting);
            action();
            return;
        }
        waiting.0.push_back(Box::new(action));
    }

    /// The tick's turn for the actions that wait: each runs once the
    /// changes before it have landed.
    fn run_waiting_actions(&self) {
        while !self.changes_on_their_way() {
            let Some(action) = self.waiting_actions.borrow_mut().0.pop_front() else {
                return;
            };
            action();
        }
    }

    /// Undo or redo change `id`. The step takes the font's lock. While
    /// another process holds the font (an agent that saves), the window does
    /// not wait for it: the step is kept, the status line says that it
    /// waits, and the tick makes it once the font is free.
    fn step_history(&self, undo: bool, id: u64) {
        let free = self
            .session
            .borrow()
            .as_ref()
            .is_some_and(|s| loveletter_font::hold_against_edits(s.store().root()).is_some());
        if !free {
            self.waiting_step.set(Some((undo, id)));
            let _ = self.status.set_text(tr!(
                "Waiting for another process to finish changing the font\u{2026}"
            ));
            return;
        }
        self.waiting_step.set(None);
        // One step at a time: a second press while a step is on its way
        // would name the same change again. So it waits for the first, and
        // then names the change that Undo or Redo names by then.
        if self.stepping.get() {
            self.when_settled(move || {
                if let Some(shell) = Shell::current() {
                    if undo {
                        shell.undo();
                    } else {
                        shell.redo();
                    }
                }
            });
            return;
        }
        self.stepping.set(true);
        // The step makes the opposite step possible once it lands, so that
        // item is offered now: Redo pressed right after Undo waits for the
        // undo and then takes it back, as a person who presses Ctrl+Z and
        // Ctrl+Y expects.
        if let Some(menus) = self.menus.borrow().as_ref() {
            let _ = enable(if undo { &menus.redo } else { &menus.undo }, true);
        }
        // The step is made off the main thread, by a session of its own.
        // Taking back a change that drew hundreds of glyphs draws them
        // again, which takes seconds, and the window must keep answering
        // meanwhile (a press that waited for it timed out). The window
        // follows the write as it follows any other, which also names the
        // change on the last-change line.
        crate::long_work::later(
            self,
            move |session| {
                let stepped = if undo {
                    session.undo(&[id])
                } else {
                    session.redo(&[id])
                }?;
                let changed: Vec<String> = stepped.into_iter().flat_map(|e| e.glyphs).collect();
                // The other styles that a family-wide change was stepped in
                // too, as `undo` reports them in `carried`.
                Ok((changed, session.take_carry()))
            },
            move |shell, outcome| {
                shell.stepping.set(false);
                match outcome {
                    Ok((changed, carry)) => {
                        shell.refresh();
                        let line = stepped_line(undo, &carry);
                        if !line.is_empty() {
                            let shown = shell.last_change.text();
                            let _ = shell.last_change.set_text(&if shown.is_empty() {
                                line
                            } else {
                                format!("{shown}; {line}")
                            });
                        }
                        // The change in view: the first glyph that it
                        // changed, in grid order, as in the other two apps.
                        let first = shell
                            .of_font(|font| {
                                ids::grid_glyphs(font)
                                    .into_iter()
                                    .find(|g| changed.contains(&g.name))
                                    .map(|g| g.name.clone())
                            })
                            .flatten();
                        if let Some(name) = first {
                            shell.reveal_in_grid(&name);
                        }
                    }
                    Err(e) => {
                        let _ = shell.status.set_text(&plain_error(
                            if undo {
                                tr!("Could not undo")
                            } else {
                                tr!("Could not redo")
                            },
                            &e,
                        ));
                        // The items are captioned again, because the
                        // history may have moved.
                        let _ = shell.update_history_items();
                    }
                }
            },
        );
    }

    /// Name a change of the font on the last-change line, in the words of
    /// the history: who made it and what it did. Every change goes through
    /// here, whether this window made it or another process did, so the line
    /// reads the same as `loveletter history` does for its newest change.
    fn show_change(&self, change: &loveletter_font::Change) {
        let _ = self
            .last_change
            .set_text(&ids::last_change_line(&change.actor, &change.summary));
    }

    /// File › Open…: the file picker of Windows, for a designspace or for a
    /// file of a UFO. The font that the person chooses takes the place of
    /// the open one. Cancel changes nothing.
    pub fn choose_font(&self) {
        if let Err(e) = self.show_font_picker() {
            crate::log::line(&format!("the file picker could not be shown: {e}"));
            let _ = self.status.set_text(&format!(
                "{}: {}",
                tr!("Could not open the font"),
                e.message()
            ));
        }
    }

    fn show_font_picker(&self) -> Result<()> {
        let picker =
            FileOpenPicker::CreateInstance(self.window.cast::<IWindow2>()?.AppWindow()?.Id()?)?;
        // A UFO is a folder, which a file picker does not choose. So the
        // picker also shows the UFO's own files, and one of them stands for
        // its UFO.
        let kinds = picker.FileTypeFilter()?;
        kinds.Append(&HSTRING::from(".designspace"))?;
        kinds.Append(&HSTRING::from(".plist"))?;
        // The picker starts in the folder that holds the open font, so that
        // the person sees the font and the fonts beside it. With no font
        // open, the picker starts where Windows puts it: in the folder that
        // the person used last. A picker that refuses the folder starts
        // there too, so the refusal is not an error.
        let beside = self.session.borrow().as_ref().and_then(|s| s.folder());
        if let Some(folder) = beside
            && let Ok(picker) = picker.cast::<IFileOpenPicker2>()
        {
            let _ = picker.SetSuggestedFolder(&folder.display().to_string());
        }
        // The picker answers on a thread of its own, and the window belongs
        // to this one. So the answer comes back through this thread's queue.
        let queue = DispatcherQueue::GetForCurrentThread()?;
        picker.PickSingleFileAsync()?.when(move |picked| {
            // Cancel gives no file.
            let Ok(path) = picked.and_then(|file| file.Path()) else {
                return;
            };
            let path = font_of(Path::new(&path));
            let opening = DispatcherQueueHandler::new(move || {
                let shell = SHELL.with(|s| s.borrow().clone());
                if let Some(shell) = shell {
                    shell.open_path(&path);
                }
            });
            if let Err(e) = queue.TryEnqueue(&opening) {
                crate::log::line(&format!("the chosen font could not be opened: {e}"));
            }
        })
    }

    /// Help › About Loveletter: the name, the version, the author and the
    /// repository.
    pub fn about(&self) {
        let _ = self.show_about();
    }

    fn show_about(&self) -> Result<()> {
        let dialog = crate::markup::dialog()?;
        identify(&dialog, ids::ABOUT_WINDOW)?;
        AutomationProperties::SetName(&dialog, tr!("About Loveletter"))?;
        dialog.SetTitle(&PropertyValue::CreateString(ids::APP_TITLE)?)?;
        let lines = StackPanel::new()?;
        lines.SetSpacing(4.0)?;
        let children = lines.cast::<IPanel>()?.Children()?;
        let name_line = text_block(ids::APP_TITLE)?;
        identify(&name_line, ids::ABOUT_NAME)?;
        children.Append(&name_line)?;
        let version = text_block(&ids::about_version_line(env!("CARGO_PKG_VERSION")))?;
        identify(&version, ids::ABOUT_VERSION)?;
        children.Append(&version)?;
        let author = text_block(&ids::about_author_line(ids::APP_AUTHOR))?;
        identify(&author, ids::ABOUT_AUTHOR)?;
        children.Append(&author)?;
        // The repository, as a link that shows the address. Narrator reads
        // the address and says that it is a link. Windows opens the address
        // in the person's web browser only when the person presses the link.
        let repository = HyperlinkButton::new()?;
        identify(&repository, ids::ABOUT_REPOSITORY)?;
        repository
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(ids::APP_REPOSITORY)?)?;
        repository.SetNavigateUri(&Uri::CreateUri(ids::APP_REPOSITORY)?)?;
        AutomationProperties::SetHelpText(&repository, ids::about_repository_help())?;
        children.Append(&repository)?;
        children.Append(&closing_button(&dialog, ids::ABOUT_CLOSE, tr!("Close"))?)?;
        dialog.cast::<IContentControl>()?.SetContent(&lines)?;
        dialog
            .cast::<IUIElement>()?
            .SetXamlRoot(&self.root.cast::<IUIElement>()?.XamlRoot()?)?;
        let _shown = dialog.ShowAsync()?;
        Ok(())
    }

    /// File › Exit.
    pub fn quit(&self) {
        self.keep_size();
        // The windows of their own close first: with one still open, the
        // app went on after Exit (the editor and the picture window,
        // 2026-11-16).
        crate::editor::close();
        crate::boxes::close();
        crate::compare_text::close();
        if let Ok(application) = Application::Current() {
            let _ = application.Exit();
        }
    }
}

/// The last-change line after Undo or Redo: the other styles that a
/// family-wide change was stepped in too, and those left as they are, as the
/// other two apps say it. Empty for a change of one style.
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

/// Menu actions that wait for an undo or a redo on its way (`Shell::when_settled`).
#[derive(Default)]
struct WaitingActions(std::collections::VecDeque<Box<dyn FnOnce()>>);

impl std::fmt::Debug for WaitingActions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} actions waiting", self.0.len())
    }
}
