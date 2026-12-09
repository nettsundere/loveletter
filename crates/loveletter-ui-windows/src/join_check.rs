//! The Join Check sheet lists every pair of joined letters with the score
//! that `loveletter font join check` gives it, worst first. Each row has a
//! coloured mark beside its line, which also says the score in words: red
//! for a pair that stays bad, orange for one worth a look, green for a
//! seamless one. A row puts the letter at fault in the field at the top of
//! the window, and the list stays up to date as the font changes.
//!
//! The scores take seconds, so a background task makes them on a copy of
//! the font. The sheet shows at once, with a progress ring until the scores
//! arrive, and the window keeps answering meanwhile. Closing the sheet
//! calls the scoring off. The list builds only the rows in view
//! (`row_list`), so a list of any length costs a screenful of rows.
//!
//! Under the list, the sheet shows how legible the words are. The text
//! recogniser of Windows reads the test words off the main thread, so the
//! scores show at once, and the legibility line and the misread words
//! fill in when the reading is done.
//!
//! Each row has a thumb up and a thumb down, with which the person marks
//! the pair good or bad by eye (`font join mark`). Learn from My Marks fits
//! the scores to the marks (`font join learn`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use loveletter_compile::legibility::LegibilityReading;
use loveletter_font::cursive::{ALTERNATE_ABOVE, JoinCheck};
use loveletter_font::join_marks::{JoinMarks, JoinVerdict};
use loveletter_font::{BackgroundTask, Font, Op, Polled};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::row_list::RowList;
use crate::shell::{ACTOR, Shell, plain_error};

/// How many of the worst pairs the sheet lists, as in the other two apps.
const ROWS: usize = 300;

/// The layout of one row: three marks, of which the row shows one, the
/// line that opens the letter at fault, Connect, and the two thumbs. The
/// list is one stop of Tab, and the arrow keys move between its rows. Enter
/// on a row opens the letter as the line does, and the row's context menu
/// (Shift+F10, the Menu key or a right-click) holds Connect and the thumbs.
/// So the buttons in the row are for the mouse and for a screen reader,
/// and none of them is a stop of Tab.
const ROW: &str = r#"<Grid ColumnSpacing="4">
  <Grid.ColumnDefinitions>
    <ColumnDefinition Width="Auto"/>
    <ColumnDefinition Width="*"/>
    <ColumnDefinition Width="Auto"/>
    <ColumnDefinition Width="Auto"/>
    <ColumnDefinition Width="Auto"/>
  </Grid.ColumnDefinitions>
  <FontIcon Glyph="&#xF136;" FontSize="10" VerticalAlignment="Center" Foreground="{ThemeResource SystemFillColorCriticalBrush}"/>
  <FontIcon Glyph="&#xF136;" FontSize="10" VerticalAlignment="Center" Foreground="{ThemeResource SystemFillColorCautionBrush}" Visibility="Collapsed"/>
  <FontIcon Glyph="&#xF136;" FontSize="10" VerticalAlignment="Center" Foreground="{ThemeResource SystemFillColorSuccessBrush}" Visibility="Collapsed"/>
  <Button Grid.Column="1" HorizontalAlignment="Stretch" HorizontalContentAlignment="Left" IsTabStop="False"/>
  <Button Grid.Column="2" Visibility="Collapsed" IsTabStop="False"><FontIcon Glyph="&#xE71B;"/></Button>
  <ToggleButton Grid.Column="3" Visibility="Collapsed" IsTabStop="False"><FontIcon Glyph="&#xE8E1;"/></ToggleButton>
  <ToggleButton Grid.Column="4" Visibility="Collapsed" IsTabStop="False"><FontIcon Glyph="&#xE8E0;"/></ToggleButton>
</Grid>"#;

/// Where each control stands among the children of a row's grid.
const MARKS: u32 = 0;
const LINE: u32 = 3;
const CONNECT: u32 = 4;
const GOOD: u32 = 5;
const BAD: u32 = 6;

/// What one row shows.
#[derive(Debug, Clone)]
struct Row {
    line: String,
    /// Which of the three marks: 0 red, 1 orange, 2 green.
    mark: u32,
    /// The letter that the row opens.
    letter: String,
    /// A pair's two letters and its mark, as the thumbs show it; nothing for
    /// a fault in a letter's own drawing.
    pair: Option<(String, String, Option<JoinVerdict>)>,
}

/// What the background task hands back: the scores, and what the sheet
/// shows beside them, read from the same copy of the font.
#[derive(Debug)]
struct Scored {
    check: loveletter_font::Result<JoinCheck>,
    stale: bool,
    marks: JoinMarks,
    took: Duration,
}

/// The sheet while it is up; the window redraws it on every change.
#[derive(Debug)]
pub struct JoinCheckView {
    rows: Rc<RowList>,
    /// What each row shows, by its place in the list.
    shown: RefCell<Vec<Row>>,
    /// What the rows say, as the list's value.
    value: Rc<RefCell<String>>,
    summary: TextBlock,
    /// Shown while the scores are made.
    scoring_ring: ProgressRing,
    scoring: RefCell<Option<BackgroundTask<Scored>>>,
    /// When the scores were asked for, for the log.
    asked: Cell<Option<Instant>>,
    /// Whether the rows show any scores yet.
    scored_once: Cell<bool>,
    /// Set while the rows are filled, so that a thumb set to show a mark is
    /// not taken for a press.
    filling: Cell<bool>,
    legibility: TextBlock,
    /// Shown only while the recogniser reads, so that a reading of any
    /// length shows as work in progress.
    reading_ring: ProgressRing,
    misread: TextBlock,
    learned: TextBlock,
    /// What Learn from My Marks said, which stays up when the scores that
    /// its change asked for arrive.
    learned_note: RefCell<Option<String>>,
    /// Clear Marks, grey while no pair is marked.
    clear: Button,
    reading: RefCell<LegibilityReading>,
    /// The context menu of every row, and the row that it opened on.
    menu: RowMenu,
}

/// The context menu of the rows: Open, Connect and the two thumbs. One
/// menu serves every row; it acts on the row that it opened on.
#[derive(Debug)]
struct RowMenu {
    flyout: MenuFlyout,
    open: MenuFlyoutItem,
    connect: MenuFlyoutItem,
    good: ToggleMenuFlyoutItem,
    bad: ToggleMenuFlyoutItem,
    place: Cell<Option<usize>>,
}

impl RowMenu {
    fn new() -> Result<RowMenu> {
        let flyout = MenuFlyout::new()?;
        let items = flyout.Items()?;
        let open = MenuFlyoutItem::new()?;
        identify(&open, ids::JOIN_CHECK_MENU_OPEN)?;
        let connect = MenuFlyoutItem::new()?;
        identify(&connect, ids::JOIN_CHECK_MENU_CONNECT)?;
        let good = ToggleMenuFlyoutItem::new()?;
        identify(&good, ids::JOIN_CHECK_MENU_GOOD)?;
        let bad = ToggleMenuFlyoutItem::new()?;
        identify(&bad, ids::JOIN_CHECK_MENU_BAD)?;
        items.Append(&open)?;
        items.Append(&MenuFlyoutSeparator::new()?)?;
        items.Append(&connect)?;
        items.Append(&good)?;
        items.Append(&bad)?;
        open.Click(|_, _| act_on_menu_row(|_, place, _| open_row(place)))?
            .forget();
        connect
            .Click(|_, _| {
                act_on_menu_row(|shell, _, row| {
                    if let Some((left, right, _)) = row.pair {
                        connect_join(shell, &left, &right);
                    }
                });
            })?
            .forget();
        for (item, verdict) in [(&good, JoinVerdict::Good), (&bad, JoinVerdict::Bad)] {
            item.cast::<MenuFlyoutItem>()?
                .Click(move |_, _| {
                    act_on_menu_row(|shell, _, row| {
                        if let Some((left, right, _)) = row.pair {
                            mark_join(shell, &left, &right, verdict);
                        }
                    });
                })?
                .forget();
        }
        // The captions follow the language, and the items follow the row
        // that the menu opens on.
        flyout
            .cast::<IFlyoutBase>()?
            .Opening(|_, _| {
                if let Some(view) = Shell::current().and_then(|shell| shell.join_check_view()) {
                    let _ = view.menu.opening();
                }
            })?
            .forget();
        Ok(RowMenu {
            flyout,
            open,
            connect,
            good,
            bad,
            place: Cell::new(None),
        })
    }

    /// The menu opens on a row: it learns which, and offers what that row
    /// offers. A fault in a letter's drawing has no pair to connect or mark.
    fn opening(&self) -> Result<()> {
        let place = self
            .flyout
            .cast::<IFlyoutBase>()?
            .Target()
            .ok()
            .and_then(|target| target.Tag().ok())
            .and_then(|tag| tag.cast::<IPropertyValue>().ok())
            .and_then(|tag| tag.GetInt32().ok())
            .and_then(|place| usize::try_from(place).ok());
        self.place.set(place);
        let pair = place
            .and_then(row_at)
            .and_then(|(_, row)| row.pair)
            .map(|(_, _, marked)| marked);
        self.open.SetText(tr!("Open"))?;
        self.connect.SetText(tr!("Connect"))?;
        self.good
            .cast::<MenuFlyoutItem>()?
            .SetText(tr!("Looks good"))?;
        self.bad
            .cast::<MenuFlyoutItem>()?
            .SetText(tr!("Looks bad"))?;
        for item in [
            self.connect.cast::<IControl>()?,
            self.good.cast::<IControl>()?,
            self.bad.cast::<IControl>()?,
        ] {
            item.SetIsEnabled(pair.is_some())?;
        }
        let marked = pair.flatten();
        self.good
            .cast::<IToggleMenuFlyoutItem>()?
            .SetIsChecked(marked == Some(JoinVerdict::Good))?;
        self.bad
            .cast::<IToggleMenuFlyoutItem>()?
            .SetIsChecked(marked == Some(JoinVerdict::Bad))
    }
}

/// Act on the row that the context menu opened on.
fn act_on_menu_row(act: impl FnOnce(&Shell, usize, Row)) {
    let Some(shell) = Shell::current() else {
        return;
    };
    let place = shell
        .join_check_view()
        .and_then(|view| view.menu.place.get());
    if let Some((_, row)) = place.and_then(row_at)
        && let Some(place) = place
    {
        act(&shell, place, row);
    }
}

/// Which mark a score gets: red, orange or green.
fn mark_of(score: f64) -> u32 {
    if score > ALTERNATE_ABOVE {
        0
    } else if score > ALTERNATE_ABOVE / 2.0 {
        1
    } else {
        2
    }
}

/// Show or hide `element`.
fn show_if(element: &UIElement, shown: bool) -> Result<()> {
    element.SetVisibility(if shown {
        Visibility::Visible
    } else {
        Visibility::Collapsed
    })
}

/// The place of the row that the control `sender` stands in, which the
/// fill wrote in the control's tag.
fn place_of(sender: Ref<IInspectable>) -> Option<usize> {
    let tag = sender
        .as_ref()?
        .cast::<IFrameworkElement>()
        .ok()?
        .Tag()
        .ok()?;
    usize::try_from(tag.cast::<IPropertyValue>().ok()?.GetInt32().ok()?).ok()
}

/// The row at `place` of the sheet that is up.
fn row_at(place: usize) -> Option<(Rc<Shell>, Row)> {
    let shell = Shell::current()?;
    let row = shell
        .join_check_view()?
        .shown
        .borrow()
        .get(place)
        .cloned()?;
    Some((shell, row))
}

/// A row opened by its line, by Enter on it, or by a click: the letter at
/// fault goes in the field and opens in the editor.
fn open_row(place: usize) {
    if let Some((shell, row)) = row_at(place)
        && !row.letter.is_empty()
    {
        shell.name_in_field(&row.letter);
        crate::editor::open(&shell, &row.letter);
    }
}

impl JoinCheckView {
    fn set_learned(&self, text: &str) {
        let _ = self.learned.SetText(text);
    }

    /// Offer Clear Marks while a pair is marked.
    fn set_can_clear(&self, marked: bool) {
        let _ = self
            .clear
            .cast::<IControl>()
            .and_then(|c| c.SetIsEnabled(marked));
    }

    fn set_scoring(&self, scoring: bool) {
        let _ = self
            .scoring_ring
            .cast::<UIElement>()
            .and_then(|ring| show_if(&ring, scoring));
    }

    /// Score the joins of `font` on a background task. A scoring that runs
    /// still is called off: its font is older.
    fn score(&self, font: Font) {
        if let Some(old) = self.scoring.borrow_mut().take() {
            old.cancel();
        }
        // A note of Learn from My Marks belongs to the change that it made.
        // A later change asks for scores of its own.
        *self.learned_note.borrow_mut() = None;
        self.asked.set(Some(Instant::now()));
        *self.scoring.borrow_mut() = Some(BackgroundTask::start(move |_| {
            let began = Instant::now();
            let check = loveletter_font::cursive::join_check(&font, Some(ROWS));
            Scored {
                check,
                stale: loveletter_font::JoinState::of(&font).stale(),
                marks: loveletter_font::join_marks::marks(&font),
                took: began.elapsed(),
            }
        }));
        if !self.scored_once.get() {
            let _ = self.summary.SetText(tr!("Scoring\u{2026}"));
        }
        self.set_scoring(true);
    }

    /// Ask the recogniser to read this font's test words, now or once the
    /// reading in progress ends. The window's tick collects the result.
    fn read_legibility(&self, font: Font) {
        self.reading.borrow_mut().ask(font);
        let _ = self
            .legibility
            .SetText(&ids::join_check_legibility_reading());
        let _ = self
            .reading_ring
            .cast::<IUIElement>()
            .and_then(|e| e.SetVisibility(Visibility::Visible));
    }

    /// The tick: show the scores that arrived, a finished reading, or the
    /// reader's latest step.
    pub fn poll(&self) {
        self.poll_scores();
        let result = self.reading.borrow_mut().poll();
        match result {
            Some(Ok(l)) => {
                let _ = self.legibility.SetText(&ids::join_check_legibility(&l));
                let _ = self.misread.SetText(&ids::join_check_misread(&l));
            }
            Some(Err(e)) => {
                let _ = self
                    .legibility
                    .SetText(&ids::join_check_legibility_unavailable(&e.message));
                let _ = self.misread.SetText(
                    &e.hint
                        .as_deref()
                        .map(loveletter_ui_text::message)
                        .unwrap_or_default(),
                );
            }
            None => {
                if self.reading.borrow().busy()
                    && let Some(step) = loveletter_font::progress::beside()
                {
                    let _ = self
                        .legibility
                        .SetText(&ids::join_check_legibility_step(&step));
                }
            }
        }
        if !self.reading.borrow().busy() {
            let _ = self
                .reading_ring
                .cast::<IUIElement>()
                .and_then(|e| e.SetVisibility(Visibility::Collapsed));
        }
    }

    fn poll_scores(&self) {
        let polled = match self.scoring.borrow().as_ref() {
            Some(task) => task.poll(),
            None => return,
        };
        let scored = match polled {
            Polled::Running => return,
            Polled::Done(scored) => scored,
            Polled::Stopped => {
                *self.scoring.borrow_mut() = None;
                self.set_scoring(false);
                return;
            }
        };
        *self.scoring.borrow_mut() = None;
        self.set_scoring(false);
        let waited = self
            .asked
            .get()
            .map_or(0.0, |at| at.elapsed().as_secs_f64());
        let check = match scored.check {
            Ok(check) => check,
            Err(e) => {
                let _ = self.summary.SetText(&plain_error(tr!("Join Check"), &e));
                return;
            }
        };
        let began = Instant::now();
        if let Err(e) = self.set_check(&check, scored.stale) {
            crate::log::line(&format!("the Join Check rows could not be shown: {e}"));
        }
        crate::log::line(&format!(
            "Join Check: {} pairs scored in {:.2} s off the window's thread, shown {:.2} s after they were asked for; {} rows listed in {:.3} s",
            check.pairs_scored,
            scored.took.as_secs_f64(),
            waited,
            check.pairs.len() + check.drawing_faults.len(),
            began.elapsed().as_secs_f64()
        ));
        self.scored_once.set(true);
        match self.learned_note.borrow_mut().take() {
            Some(note) => self.set_learned(&note),
            None => self.set_learned(&ids::join_check_marks(&scored.marks)),
        }
        self.set_can_clear(!scored.marks.marks.is_empty());
    }

    /// End the scoring and the reading in progress, because the sheet
    /// closes.
    fn cancel(&self) {
        if let Some(task) = self.scoring.borrow_mut().take() {
            task.cancel();
        }
        self.reading.borrow_mut().cancel();
    }

    /// Show the scored pairs, worst first, then the faults in the letters'
    /// own drawings that the joins reveal. The list fills the rows in view.
    fn set_check(&self, check: &JoinCheck, stale: bool) -> Result<()> {
        let mut summary = ids::join_check_summary(check.pairs_scored, check.worst, check.median);
        if stale {
            summary.push_str(" \u{b7} ");
            summary.push_str(&ids::join_check_stale_line());
        }
        self.summary.SetText(&summary)?;
        let mut rows: Vec<Row> = check
            .pairs
            .iter()
            .map(|p| Row {
                line: ids::join_check_marked_line(
                    &ids::join_check_line(&p.left, &p.right, p.score, &p.fix),
                    p.marked,
                    p.mark_stale,
                    &p.marked_by,
                    &p.mark_implied_by,
                ),
                mark: mark_of(p.score),
                letter: p.at_fault.clone(),
                pair: Some((
                    p.left.clone(),
                    p.right.clone(),
                    p.marked.filter(|_| !p.mark_stale),
                )),
            })
            .collect();
        // A fault in a letter's drawing gets the mark of the worst pair.
        rows.extend(check.drawing_faults.iter().map(|fault| Row {
            line: ids::join_check_fault_line(fault),
            mark: 0,
            letter: fault.glyph.clone(),
            pair: None,
        }));
        *self.value.borrow_mut() = rows
            .iter()
            .map(|r| r.line.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let count = rows.len();
        *self.shown.borrow_mut() = rows;
        self.filling.set(true);
        let shown = self.rows.show(count);
        self.filling.set(false);
        shown
    }
}

/// Fill the row at `place`: its mark, its line, and for a pair its Connect
/// button and its two thumbs. A row that the list takes for the first time
/// gets its handlers; a row that it takes again keeps them.
fn fill_row(place: usize, item: &SelectorItem, grid: &Grid) -> Result<()> {
    let Some(view) = Shell::current().and_then(|shell| shell.join_check_view()) else {
        return Ok(());
    };
    let Some(row) = view.shown.borrow().get(place).cloned() else {
        return Ok(());
    };
    let children = grid.cast::<IPanel>()?.Children()?;
    let at = |k: u32| children.GetAt(k);
    let tag = PropertyValue::CreateInt32(i32::try_from(place).unwrap_or(i32::MAX))?;
    if grid.cast::<IFrameworkElement>()?.Tag().is_err() {
        wire(&children)?;
        grid.cast::<IFrameworkElement>()?
            .SetTag(&PropertyValue::CreateString("wired")?)?;
    }
    for k in 0..3 {
        show_if(&at(MARKS + k)?, k == row.mark)?;
    }
    // Narrator reads the list item, with its place in the list. The item
    // carries its place for the context menu.
    crate::identify::name(item, &row.line)?;
    AutomationProperties::SetHelpText(
        item,
        if row.pair.is_some() {
            tr!(
                "Enter opens the letter at fault in the editor. The context menu connects the pair or marks it."
            )
        } else {
            tr!("Open the letter at fault in the editor")
        },
    )?;
    let frame = item.cast::<IFrameworkElement>()?;
    frame.SetTag(&tag)?;
    item.cast::<IUIElement>()?
        .SetContextFlyout(&view.menu.flyout)?;
    let line: Button = at(LINE)?.cast()?;
    line.cast::<IFrameworkElement>()?.SetTag(&tag)?;
    identify_named(&line, &ids::join_check_row(place), &row.line)?;
    line.cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(&row.line)?)?;
    let connect: Button = at(CONNECT)?.cast()?;
    let good: ToggleButton = at(GOOD)?.cast()?;
    let bad: ToggleButton = at(BAD)?.cast()?;
    let Some((_, _, marked)) = row.pair else {
        for control in [at(CONNECT)?, at(GOOD)?, at(BAD)?] {
            show_if(&control, false)?;
            identify(&control, "")?;
        }
        return Ok(());
    };
    connect.cast::<IFrameworkElement>()?.SetTag(&tag)?;
    identify_named(&connect, &ids::join_check_connect(place), tr!("Connect"))?;
    show_if(&at(CONNECT)?, true)?;
    for (thumb, verdict) in [(&good, JoinVerdict::Good), (&bad, JoinVerdict::Bad)] {
        thumb.cast::<IFrameworkElement>()?.SetTag(&tag)?;
        let (id, words) = if verdict == JoinVerdict::Good {
            (ids::join_check_good(place), tr!("Looks good"))
        } else {
            (ids::join_check_bad(place), tr!("Looks bad"))
        };
        identify_named(thumb, &id, words)?;
        thumb
            .cast::<IUIElement>()?
            .SetVisibility(Visibility::Visible)?;
        // The thumb shows pressed while the pair has its mark. The sheet
        // is filling, so its handler takes this for no press.
        let was = view.filling.replace(true);
        let set = thumb
            .cast::<IToggleButton>()?
            .SetIsChecked(Some(marked == Some(verdict)));
        view.filling.set(was);
        set?;
    }
    Ok(())
}

/// The handlers of a row's controls, which find the row by the place that
/// the fill wrote in each control's tag.
fn wire(children: &UIElementCollection) -> Result<()> {
    let line: Button = children.GetAt(LINE)?.cast()?;
    line.cast::<IButtonBase>()?
        .Click(|sender, _| {
            if let Some(place) = place_of(sender) {
                open_row(place);
            }
        })?
        .forget();
    let connect: Button = children.GetAt(CONNECT)?.cast()?;
    AutomationProperties::SetHelpText(
        &connect,
        tr!("Connect: lengthen the exit stroke until this pair's ink meets"),
    )?;
    connect
        .cast::<IButtonBase>()?
        .Click(|sender, _| {
            if let Some((shell, row)) = place_of(sender).and_then(row_at)
                && let Some((left, right, _)) = row.pair
            {
                connect_join(&shell, &left, &right);
            }
        })?
        .forget();
    for (k, verdict) in [(GOOD, JoinVerdict::Good), (BAD, JoinVerdict::Bad)] {
        let thumb: ToggleButton = children.GetAt(k)?.cast()?;
        AutomationProperties::SetHelpText(
            &thumb,
            if verdict == JoinVerdict::Good {
                tr!("Looks good: mark this join good, press again to take the mark away")
            } else {
                tr!("Looks bad: mark this join bad, press again to take the mark away")
            },
        )?;
        let toggle = thumb.cast::<IToggleButton>()?;
        for checked in [true, false] {
            let pressed = move |sender: Ref<IInspectable>, _: Ref<RoutedEventArgs>| {
                let Some((shell, row)) = place_of(sender).and_then(row_at) else {
                    return;
                };
                if shell
                    .join_check_view()
                    .is_some_and(|view| view.filling.get())
                {
                    return;
                }
                if let Some((left, right, _)) = row.pair {
                    mark_join(&shell, &left, &right, verdict);
                }
            };
            if checked {
                toggle.Checked(pressed)?.forget();
            } else {
                toggle.Unchecked(pressed)?.forget();
            }
        }
    }
    Ok(())
}

/// Connect: lengthen the leaving letter's exit stroke until the pair's ink
/// meets, as `font join connect` does, in one undo step. The status line
/// gives the pair's score before and after.
fn connect_join(shell: &Shell, left: &str, right: &str) {
    let failed = tr!("Could not connect the pair");
    let plan = match shell.of_font(|f| loveletter_font::cursive::connect(f, left, right)) {
        Some(Ok(plan)) => plan,
        Some(Err(e)) => return shell.set_status(&plain_error(failed, &e)),
        None => return,
    };
    let Some(op) = plan.op else {
        return shell.set_status(&ids::join_already_connected_line(left, right));
    };
    if let Err(words) = shell.op_execute(op, failed) {
        return shell.set_status(&words);
    }
    match shell.of_font(|f| loveletter_font::cursive::score_pair(f, left, right)) {
        Some(Ok(after)) => shell.set_last_change(&ids::join_connected_line(
            left,
            right,
            plan.before.score,
            after.score,
        )),
        Some(Err(e)) => shell.set_status(&plain_error(failed, &e)),
        None => {}
    }
}

/// A thumb: mark the pair good or bad by eye, or take the mark away, as
/// `font join mark` does. One undo step.
fn mark_join(shell: &Shell, left: &str, right: &str, verdict: JoinVerdict) {
    let failed = tr!("Join Check");
    match shell.of_font(|f| loveletter_font::join_marks::toggle_op(f, left, right, verdict, ACTOR))
    {
        Some(Ok(op)) => {
            if let Err(words) = shell.op_execute(op, failed) {
                shell.set_status(&words);
            }
        }
        Some(Err(e)) => shell.set_status(&plain_error(failed, &e)),
        None => {}
    }
}

/// Learn from My Marks: fit the join scores to the marks, as `font join
/// learn` does, in one undo step. The sheet then says how well the scores
/// agree with the marks, and which other pairs are probably bad.
fn learn(shell: &Shell) {
    let Some(learned) = shell.of_font(loveletter_font::join_marks::learn) else {
        return;
    };
    let failed = tr!("Learn from My Marks");
    let text = match learned {
        Ok(learned) => match shell.op_execute(
            Op::SetJoinWeights {
                weights: Some(learned.weights.clone()),
            },
            failed,
        ) {
            Ok(()) => ids::join_check_learned(&learned),
            Err(words) => words,
        },
        Err(e) => plain_error(failed, &e),
    };
    // The change asked for new scores. When they arrive, the note stays.
    if let Some(view) = shell.join_check_view() {
        view.set_learned(&text);
        *view.learned_note.borrow_mut() = Some(text);
    }
}

/// Clear Marks: every mark taken away, as `font join marks --clear` does,
/// in one undo step.
fn clear_marks(shell: &Shell) {
    let Some((count, op)) = shell.of_session(|session| {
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
    match shell.op_execute(op, tr!("Could not clear the marks")) {
        Ok(()) => shell.set_last_change(&ids::join_marks_cleared_line(count)),
        Err(words) => shell.set_status(&words),
    }
}

/// The font changed: score the joins again, as `font join check` gives
/// them, and read the words again. Both run off the window's thread, and
/// the rows that are up stay until the new scores arrive.
pub fn refresh(shell: &Shell) {
    let Some(view) = shell.join_check_view() else {
        return;
    };
    let began = Instant::now();
    let Some(font) = shell.of_font(Font::clone) else {
        return;
    };
    view.read_legibility(font.clone());
    let copied = began.elapsed();
    view.score(font);
    crate::log::line(&format!(
        "Join Check: scores and a reading asked for; the two copies of the font took {:.3} s",
        copied.as_secs_f64()
    ));
}

/// Font › Join Check…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    let joined = shell
        .of_font(loveletter_font::cursive::is_joined)
        .unwrap_or(false);
    if !joined {
        shell.set_status(tr!(
            "Open or create a font whose letters join to check its joins."
        ));
        return;
    }
    let began = Instant::now();
    if let Err(e) = build(&shell) {
        crate::log::line(&format!("the Join Check sheet could not be shown: {e}"));
    }
    crate::log::line(&format!(
        "Join Check: the sheet was built in {:.3} s",
        began.elapsed().as_secs_f64()
    ));
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    // The buttons stand above the list, which can be three hundred rows.
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="520">
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <ProgressRing x:Name="Scoring" IsActive="True" Width="16" Height="16" Visibility="Collapsed"/>
    <TextBlock x:Name="Summary" Grid.Column="1" VerticalAlignment="Center" TextWrapping="Wrap"/>
    <Button x:Name="Learn" Grid.Column="2"/>
    <Button x:Name="ClearMarks" Grid.Column="3" IsEnabled="False"/>
    <Button x:Name="Close" Grid.Column="4"/>
  </Grid>
  <TextBlock x:Name="Learned" TextWrapping="Wrap" IsTextSelectionEnabled="True"/>
  <StackPanel Orientation="Horizontal" Spacing="8">
    <ProgressRing x:Name="Reading" IsActive="True" Width="16" Height="16"/>
    <TextBlock x:Name="Legibility" TextWrapping="Wrap" VerticalAlignment="Center"/>
  </StackPanel>
  <TextBlock x:Name="Misread" TextWrapping="Wrap" IsTextSelectionEnabled="True"/>
  <ContentControl x:Name="TableHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let rows = RowList::new(tr!("Joined pairs"), 340.0, ROW, fill_row, open_row)?;
    let (table, value) = crate::picture::list(
        ids::JOIN_CHECK_TABLE,
        tr!("Joined pairs"),
        &rows.list.cast::<UIElement>()?,
    )?;
    crate::markup::find::<_, ContentControl>(&panel, "TableHost")?
        .cast::<IContentControl>()?
        .SetContent(&table)?;
    let title = tr!("Join Check");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::JOIN_CHECK_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let summary: TextBlock = crate::markup::find(&panel, "Summary")?;
    identify(&summary, ids::JOIN_CHECK_SUMMARY)?;
    let scoring_ring: ProgressRing = crate::markup::find(&panel, "Scoring")?;
    crate::identify::name(&scoring_ring, tr!("Scoring\u{2026}"))?;
    let learned: TextBlock = crate::markup::find(&panel, "Learned")?;
    identify(&learned, ids::JOIN_CHECK_LEARNED)?;
    let legibility: TextBlock = crate::markup::find(&panel, "Legibility")?;
    identify(&legibility, ids::JOIN_CHECK_LEGIBILITY)?;
    let reading_ring: ProgressRing = crate::markup::find(&panel, "Reading")?;
    identify_named(
        &reading_ring,
        ids::JOIN_CHECK_READING,
        &ids::join_check_legibility_reading(),
    )?;
    let misread: TextBlock = crate::markup::find(&panel, "Misread")?;
    identify(&misread, ids::JOIN_CHECK_MISREAD)?;
    AutomationProperties::SetHelpText(
        &misread,
        tr!("Test words the platform's text recogniser misread"),
    )?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let learn_button = button("Learn", ids::JOIN_CHECK_LEARN, tr!("Learn from My Marks"))?;
    AutomationProperties::SetHelpText(
        &learn_button,
        tr!(
            "Fit the join scores to the pairs you marked: every pair marked bad then scores worse than every pair marked good"
        ),
    )?;
    learn_button
        .cast::<IButtonBase>()?
        .Click(|_, _| {
            if let Some(shell) = Shell::current() {
                learn(&shell);
            }
        })?
        .forget();
    let clear = button(
        "ClearMarks",
        ids::JOIN_CHECK_CLEAR_MARKS,
        tr!("Clear Marks"),
    )?;
    AutomationProperties::SetHelpText(&clear, tr!("Take every mark away, in one undo step"))?;
    clear
        .cast::<IButtonBase>()?
        .Click(|_, _| {
            if let Some(shell) = Shell::current() {
                clear_marks(&shell);
            }
        })?
        .forget();
    let closing = dialog.clone();
    let close = button("Close", ids::JOIN_CHECK_CLOSE, tr!("Close"))?;
    close
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    // When the dialog goes, however it goes, no scoring and no reading
    // stays running.
    dialog
        .Closed(|_, _| {
            if let Some(shell) = Shell::current() {
                if let Some(view) = shell.join_check_view() {
                    view.cancel();
                }
                shell.set_join_check_view(None);
            }
        })?
        .forget();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &close.cast::<UIElement>()?)?;

    shell.set_join_check_view(Some(Rc::new(JoinCheckView {
        rows,
        shown: RefCell::new(Vec::new()),
        value,
        summary,
        scoring_ring,
        scoring: RefCell::new(None),
        asked: Cell::new(None),
        scored_once: Cell::new(false),
        filling: Cell::new(false),
        legibility,
        reading_ring,
        misread,
        learned,
        learned_note: RefCell::new(None),
        clear,
        reading: RefCell::new(LegibilityReading::default()),
        menu: RowMenu::new()?,
    })));
    refresh(shell);

    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
