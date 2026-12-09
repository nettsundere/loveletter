//! Font › Kerning Pairs…: every pair that `kern list` lists, with whether it
//! was set by hand. A search narrows the list by glyph names or characters,
//! and Vertical lists the column pairs, as `kern list --vertical` does.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use loveletter_font::kern_marks::KernVerdict;
use loveletter_ui_ids::{self as ids, kerning_pairs};
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

thread_local! {
    /// The sheet while it is open.
    static OPEN: RefCell<Option<Rc<View>>> = const { RefCell::new(None) };
}

#[derive(Debug)]
struct View {
    search: TextBox,
    by_hand: CheckBox,
    vertical: CheckBox,
    summary: TextBlock,
    list: ListView,
    value: Rc<RefCell<String>>,
    error: TextBlock,
    good: Button,
    clear: Button,
    /// The pairs listed, top to bottom, and the chosen one by its sides.
    rows: RefCell<Vec<kerning_pairs::Pair>>,
    selected: RefCell<Option<(String, String)>>,
    /// The list is being filled, so its selection events are the filling's.
    filling: Cell<bool>,
}

fn ticked(check: &CheckBox) -> bool {
    check
        .cast::<IToggleButton>()
        .and_then(|t| t.IsChecked())
        .unwrap_or(false)
}

impl View {
    /// Draw the list for the search and the switches as they stand, from the
    /// font as it stands: after a change to either.
    fn draw(&self, shell: &Shell) {
        let search = self
            .search
            .Text()
            .map(|t| t.to_string())
            .unwrap_or_default();
        let by_hand_only = ticked(&self.by_hand);
        let vertical = ticked(&self.vertical);
        let Some((listed, total, summary)) = shell.of_session(|session| {
            let font = session.font();
            let pairs = kerning_pairs::pairs(font, vertical);
            let by_character = kerning_pairs::glyphs_by_character(font);
            let found = kerning_pairs::matching(&pairs, &by_character, &search, by_hand_only);
            let listed: Vec<kerning_pairs::Pair> = found
                .iter()
                .take(kerning_pairs::LISTED)
                .map(|p| (*p).clone())
                .collect();
            let by_hand = pairs.iter().filter(|p| p.by_hand).count();
            let searched = !search.trim().is_empty() || by_hand_only;
            let summary = kerning_pairs::summary(pairs.len(), by_hand, found.len(), searched);
            (listed, pairs.len(), summary)
        }) else {
            return;
        };
        let lines: Vec<String> = listed.iter().map(kerning_pairs::line).collect();
        let _ = self.summary.SetText(&summary);
        let value = kerning_pairs::value(&lines, total);
        *self.value.borrow_mut() = value.clone();
        let chosen = self.selected.borrow().as_ref().and_then(|(first, second)| {
            listed
                .iter()
                .position(|p| p.first == *first && p.second == *second)
        });
        self.filling.set(true);
        let _ = (|| -> Result<()> {
            let items = self.list.cast::<IItemsControl>()?.Items()?;
            items.Clear()?;
            if lines.is_empty() {
                items.Append(&PropertyValue::CreateString(&value)?)?;
            }
            for (i, line) in lines.iter().enumerate() {
                let item: ListViewItem = crate::markup::load(&format!(
                    r#"<ListViewItem {namespaces}/>"#,
                    namespaces = crate::markup::NAMESPACES
                ))?;
                identify_named(&item, &ids::pair_row(i), line)?;
                item.cast::<IContentControl>()?
                    .SetContent(&PropertyValue::CreateString(line)?)?;
                items.Append(&item)?;
            }
            self.list
                .cast::<ISelector>()?
                .SetSelectedIndex(chosen.map_or(-1, |i| i32::try_from(i).unwrap_or(-1)))
        })();
        self.filling.set(false);
        *self.rows.borrow_mut() = listed;
        self.enable_buttons();
    }

    fn chosen(&self) -> Option<kerning_pairs::Pair> {
        let (first, second) = self.selected.borrow().clone()?;
        self.rows
            .borrow()
            .iter()
            .find(|p| p.first == first && p.second == second)
            .cloned()
    }

    /// Mark Good and Clear Mark act on a chosen pair that they would change.
    fn enable_buttons(&self) {
        let chosen = self.chosen();
        let enable = |button: &Button, on: bool| {
            let _ = button.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
        };
        enable(
            &self.good,
            chosen.as_ref().is_some_and(|p| p.can_mark_good()),
        );
        enable(
            &self.clear,
            chosen.as_ref().is_some_and(|p| p.can_clear_mark()),
        );
    }
}

fn choose() {
    let Some(view) = OPEN.with(|o| o.borrow().clone()) else {
        return;
    };
    if view.filling.get() {
        return;
    }
    let index = view
        .list
        .cast::<ISelector>()
        .and_then(|s| s.SelectedIndex())
        .ok()
        .and_then(|i| usize::try_from(i).ok());
    let pair = index.and_then(|i| view.rows.borrow().get(i).cloned());
    *view.selected.borrow_mut() = pair.map(|p| (p.first, p.second));
    let _ = view.error.SetText("");
    view.enable_buttons();
}

/// Mark Good or Clear Mark: the op that `kern mark` makes on the chosen
/// pair, in one undo step. The list follows through the refresh.
fn mark(verdict: KernVerdict) {
    let (Some(shell), Some(view)) = (Shell::current(), OPEN.with(|o| o.borrow().clone())) else {
        return;
    };
    let Some(pair) = view.chosen() else {
        let _ = view
            .error
            .SetText(tr!("Choose a pair in the list to mark it."));
        return;
    };
    let op = shell.of_session(|session| {
        loveletter_font::kern_marks::mark_op(
            session.font(),
            &pair.first,
            &pair.second,
            verdict,
            session.actor(),
        )
    });
    let said = match op {
        Some(Ok(Some(op))) => shell
            .op_execute(op, tr!("Could not mark the pair"))
            .err()
            .unwrap_or_default(),
        Some(Err(e)) => plain_error(tr!("Could not mark the pair"), &e),
        Some(Ok(None)) | None => String::new(),
    };
    let _ = view.error.SetText(&said);
}

/// Draw the list again from the font as it stands now: the window calls
/// this after every change to the font, whoever made it.
pub fn refresh(shell: &Shell) {
    if let Some(view) = OPEN.with(|o| o.borrow().clone()) {
        view.draw(shell);
    }
}

fn redraw() {
    if let Some(shell) = Shell::current() {
        refresh(&shell);
    }
}

/// Font › Kerning Pairs…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if OPEN.with(|o| o.borrow().is_some()) {
        return;
    }
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to kern it."));
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!("the Kerning Pairs sheet could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="480">
  <TextBox x:Name="Search"/>
  <StackPanel Orientation="Horizontal" Spacing="12">
    <CheckBox x:Name="ByHand"/>
    <CheckBox x:Name="Vertical"/>
  </StackPanel>
  <TextBlock x:Name="Summary" TextWrapping="Wrap" Opacity="0.7"/>
  <ContentControl x:Name="ListHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <Button x:Name="Good"/>
    <Button x:Name="Clear" Grid.Column="1"/>
    <Button x:Name="Close" Grid.Column="3"/>
  </Grid>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let list: ListView = crate::markup::load(&format!(
        r#"<ListView {namespaces} Height="300" SelectionMode="Single"/>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let (table, value) = crate::picture::list(
        ids::PAIRS_TABLE,
        tr!("Kerning Pairs"),
        &list.cast::<UIElement>()?,
    )?;
    crate::markup::find::<_, ContentControl>(&panel, "ListHost")?
        .cast::<IContentControl>()?
        .SetContent(&table)?;

    let title = tr!("Kerning Pairs");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::PAIRS_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let search: TextBox = crate::markup::find(&panel, "Search")?;
    identify_named(&search, ids::PAIRS_SEARCH, tr!("Search pairs"))?;
    search.SetPlaceholderText(tr!("Search pairs"))?;
    ToolTipService::SetToolTip(
        &search,
        &PropertyValue::CreateString(tr!(
            "A glyph's name or character, or two of them for one pair (AV or A V)"
        ))?,
    )?;
    let check = |name: &str, id: &str, caption: &str| -> Result<CheckBox> {
        let check: CheckBox = crate::markup::find(&panel, name)?;
        identify_named(&check, id, caption)?;
        check
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(check)
    };
    let by_hand = check("ByHand", ids::PAIRS_BY_HAND, tr!("Only Set by Hand"))?;
    let vertical = check("Vertical", ids::PAIRS_VERTICAL, tr!("Vertical"))?;
    let summary: TextBlock = crate::markup::find(&panel, "Summary")?;
    identify(&summary, ids::PAIRS_SUMMARY)?;
    let close: Button = crate::markup::find(&panel, "Close")?;
    identify_named(&close, ids::PAIRS_CLOSE, tr!("Close"))?;
    close
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(tr!("Close"))?)?;

    let error: TextBlock = crate::markup::find(&panel, "Error")?;
    identify(&error, ids::PAIRS_ERROR)?;
    let button = |name: &str, id: &str, caption: &str, tip: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        ToolTipService::SetToolTip(&button, &PropertyValue::CreateString(tip)?)?;
        Ok(button)
    };
    let good = button(
        "Good",
        ids::PAIRS_MARK_GOOD,
        tr!("Mark Good"),
        tr!(
            "The voice learns from the pair: an agent's pair, or one the measure kerned, kept at its value"
        ),
    )?;
    let clear = button(
        "Clear",
        ids::PAIRS_CLEAR_MARK,
        tr!("Clear Mark"),
        tr!("Take back the good mark on an agent's pair"),
    )?;
    let view = Rc::new(View {
        search: search.clone(),
        by_hand: by_hand.clone(),
        vertical: vertical.clone(),
        summary,
        list: list.clone(),
        value,
        error,
        good: good.clone(),
        clear: clear.clone(),
        rows: RefCell::new(Vec::new()),
        selected: RefCell::new(None),
        filling: Cell::new(false),
    });
    OPEN.with(|o| *o.borrow_mut() = Some(view));
    refresh(shell);

    search.TextChanged(|_, _| redraw())?.forget();
    list.cast::<ISelector>()?
        .SelectionChanged(|_, _| choose())?
        .forget();
    for (button, verdict) in [(&good, KernVerdict::Good), (&clear, KernVerdict::Clear)] {
        button
            .cast::<IButtonBase>()?
            .Click(move |_, _| mark(verdict))?
            .forget();
    }
    for check in [&by_hand, &vertical] {
        check
            .cast::<IButtonBase>()?
            .Click(|_, _| redraw())?
            .forget();
    }
    let closing = dialog.clone();
    close
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    dialog
        .Closed(|_, _| {
            OPEN.with(|o| o.borrow_mut().take());
        })?
        .forget();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &search.cast::<UIElement>()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
