//! A list whose rows WinUI builds only while they are in view. The list
//! is a `ListView`. Its items are the places of the rows (0, 1, 2…), and
//! one row's layout is its template. The sheet that owns the list keeps
//! what the rows say. The list asks the sheet to fill a row when WinUI
//! shows that row, and to fill the rows on screen again when what they say
//! changes.
//!
//! So a list of thousands of rows holds about a screenful of rows, in the
//! window and in the accessibility tree, and showing a new list costs about
//! a screenful of rows. A list that built every row (a `StackPanel` of
//! buttons) cost the window's thread seconds to build. Every search of the
//! accessibility tree, by a screen reader or a test, then cost the thread
//! seconds more (item 547).
//!
//! The list is one stop of Tab. The arrow keys move between its rows, and
//! Enter or a click on a row opens it (`ItemClick`). Narrator reads a row
//! by the words that the sheet gives it, with its place in the list.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows_core::*;

use crate::bindings::*;

/// Fills the row at a place: its container (the list item, which Narrator
/// reads) and the root of its template.
type Fill = Box<dyn Fn(usize, &SelectorItem, &Grid) -> Result<()>>;

/// A row on screen: its container, the root of its layout, and the place
/// that it shows.
type Shown = (SelectorItem, Grid, usize);

pub struct RowList {
    pub list: ListView,
    shown: RefCell<Vec<Shown>>,
    fill: Fill,
    /// How many rows the list holds.
    count: Cell<usize>,
}

impl std::fmt::Debug for RowList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowList")
            .field("count", &self.count.get())
            .field("shown", &self.shown.borrow().len())
            .finish_non_exhaustive()
    }
}

impl RowList {
    /// A list named `words` for Narrator, `height` pixels tall, whose rows
    /// have the layout `row`: a `Grid` in markup, without the namespaces.
    /// `fill` fills a row from its place, and `open` acts on a row that a
    /// person opens with Enter or a click.
    pub fn new(
        words: &str,
        height: f64,
        row: &str,
        fill: impl Fn(usize, &SelectorItem, &Grid) -> Result<()> + 'static,
        open: impl Fn(usize) + 'static,
    ) -> Result<Rc<RowList>> {
        // A list in a dialog gets its height here: in a panel that would let
        // it grow, a ListView builds every row, as a StackPanel does.
        let list: ListView = crate::markup::load(&format!(
            r#"<ListView {namespaces} Height="{height}" SelectionMode="None" IsItemClickEnabled="True">
  <ListView.ItemContainerStyle>
    <Style TargetType="ListViewItem">
      <Setter Property="HorizontalContentAlignment" Value="Stretch"/>
    </Style>
  </ListView.ItemContainerStyle>
  <ListView.ItemTemplate>
    <DataTemplate>{row}</DataTemplate>
  </ListView.ItemTemplate>
</ListView>"#,
            namespaces = crate::markup::NAMESPACES
        ))?;
        crate::identify::name(&list, words)?;
        let rows = Rc::new(RowList {
            list,
            shown: RefCell::new(Vec::new()),
            fill: Box::new(fill),
            count: Cell::new(0),
        });
        let base: IListViewBase = rows.list.cast()?;
        base.ItemClick(move |_, args| {
            let place = args
                .as_ref()
                .and_then(|a| a.ClickedItem().ok())
                .and_then(|item| item.cast::<IPropertyValue>().ok())
                .and_then(|item| item.GetInt32().ok())
                .and_then(|place| usize::try_from(place).ok());
            if let Some(place) = place {
                open(place);
            }
        })?
        .forget();
        let weak = Rc::downgrade(&rows);
        base.ContainerContentChanging(move |_, args| {
            if let (Some(rows), Ok(args)) = (weak.upgrade(), args.ok())
                && let Err(e) = rows.changing(args)
            {
                crate::log::line(&format!("a row of a list could not be filled: {e}"));
            }
        })?
        .forget();
        Ok(rows)
    }

    /// WinUI shows a row, or takes its container back.
    fn changing(&self, args: &ContainerContentChangingEventArgs) -> Result<()> {
        let container = args.ItemContainer()?;
        let root: Grid = container
            .cast::<IContentControl>()?
            .ContentTemplateRoot()?
            .cast()?;
        self.shown.borrow_mut().retain(|(c, ..)| *c != container);
        if args.InRecycleQueue()? {
            return Ok(());
        }
        let Ok(place) = usize::try_from(args.ItemIndex()?) else {
            return Ok(());
        };
        self.shown
            .borrow_mut()
            .push((container.clone(), root.clone(), place));
        if place < self.count.get() {
            (self.fill)(place, &container, &root)?;
        }
        Ok(())
    }

    /// The list holds `count` rows now, and the rows on screen show what
    /// their places say now. The rows keep their places: the list stays
    /// where the person scrolled it, and the focus stays on its row.
    pub fn show(&self, count: usize) -> Result<()> {
        let items = self.list.cast::<IItemsControl>()?.Items()?;
        let had = usize::try_from(items.Size()?).unwrap_or(0);
        self.count.set(count);
        if had == 0 || had.abs_diff(count) > 64 {
            // One change for the whole list, not one for each row.
            let places = (0..count)
                .map(|place| {
                    PropertyValue::CreateInt32(i32::try_from(place).unwrap_or(i32::MAX)).map(Some)
                })
                .collect::<Result<Vec<_>>>()?;
            items.ReplaceAll(&places)?;
        } else {
            for _ in count..had {
                items.RemoveAtEnd()?;
            }
            for place in had..count {
                items.Append(&PropertyValue::CreateInt32(
                    i32::try_from(place).unwrap_or(i32::MAX),
                )?)?;
            }
        }
        let shown = self.shown.borrow().clone();
        for (container, root, place) in shown {
            if place < count {
                (self.fill)(place, &container, &root)?;
            }
        }
        Ok(())
    }
}
