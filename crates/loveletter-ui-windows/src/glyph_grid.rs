//! The glyph overview: a `GridView` of cells, one per glyph in grid order,
//! each with the glyph's shape and its name and status underneath.
//!
//! The grid holds the glyph names as its items and builds a cell, and
//! draws its glyph, only when WinUI shows one (`ContainerContentChanging`).
//! So a font of twenty thousand glyphs keeps the cells on screen and as many
//! nodes in the accessibility tree, and a change to one glyph draws one
//! cell. A cell carries the identifiers that the other two
//! apps give theirs: `glyph-cell-<name>-menu` on the whole cell,
//! `glyph-cell-<name>-view` on the drawing (value `outline:<sha>`), and
//! `glyph-cell-<name>` on the name label (value `<name> <status>`).
//!
//! A click on a cell, or Enter on it, opens its glyph in the editor. Its
//! context menu (a right-click, Shift+F10 or the Menu key) copies its
//! character or its name. That menu is one for the whole grid, not one per
//! cell: it copies from the cell that it opened on.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use loveletter_font::{Font, GlyphStatus};
use loveletter_render::outline_sha;
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named, name};
use crate::picture::Picture;

pub const CELL_WIDTH: f64 = 124.0;
pub const CELL_HEIGHT: f64 = 102.0;

/// The cell's panel, which [`GlyphGrid::fill`] fills with the drawing and
/// the label of the glyph that it shows.
const CELL_TEMPLATE: &str = "<DataTemplate xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation'>\
    <StackPanel Spacing='2' Margin='4' /></DataTemplate>";

/// What one cell shows, kept beside the font so that a refresh can tell
/// which cells changed without drawing any of them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CellSpec {
    name: String,
    /// The first character that the glyph draws, or nothing.
    character: String,
    text: String,
    placeholder: bool,
    outline_sha: String,
    /// The badge of an alternate (its feature) or of a base with regional
    /// forms (their locales): its identifier, its text and what a screen
    /// reader announces for it.
    badge: Option<(String, String, String)>,
}

/// A cell that is on screen: its drawing and its label.
#[derive(Debug)]
struct BuiltCell {
    picture: Rc<Picture>,
    label: TextBlock,
    /// The cell's badge, collapsed while the glyph has none.
    badge: TextBlock,
}

/// Draws a glyph of the open font by name, or `None` when the font cannot
/// be read right now. The shell gives it to the grid, which asks only for
/// the glyphs that it shows.
type SceneOf = Box<dyn Fn(&str) -> Option<loveletter_render::Scene>>;

/// The overview and the cells it has built.
pub struct GlyphGrid {
    pub view: GridView,
    cells: RefCell<Vec<CellSpec>>,
    /// Where each glyph stands in `cells`, so that a cell finds its glyph
    /// without reading the whole list.
    places: RefCell<HashMap<String, usize>>,
    scene_of: SceneOf,
    /// The cells on screen, kept alive while WinUI shows them. A cell that
    /// WinUI takes back for another glyph leaves the map.
    built: RefCell<HashMap<String, BuiltCell>>,
    /// The context menu of every cell.
    menu: MenuFlyout,
    /// The glyph that the grid was last asked to show, until the person
    /// scrolls away from it.
    held: RefCell<Option<Held>>,
    /// What the grid showed after its last layout: the first and the last
    /// cell in view, and its width in pixels.
    laid_out: Cell<(i32, i32, i32)>,
}

/// A glyph that the grid was asked to show ([`GlyphGrid::reveal`]).
#[derive(Debug, Clone)]
struct Held {
    name: String,
    to_top: bool,
    /// Whether a layout has had the glyph's cell in view since.
    seen: bool,
}

impl std::fmt::Debug for GlyphGrid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlyphGrid")
            .field("cells", &self.cells.borrow().len())
            .field("built", &self.built.borrow().len())
            .finish_non_exhaustive()
    }
}

impl GlyphGrid {
    pub fn new(
        scene_of: impl Fn(&str) -> Option<loveletter_render::Scene> + 'static,
    ) -> Result<Rc<GlyphGrid>> {
        let view = GridView::new()?;
        identify_named(&view, ids::GLYPH_LIST, tr!("Glyphs"))?;
        let list: IListViewBase = view.cast()?;
        list.SetSelectionMode(ListViewSelectionMode::None)?;
        list.SetIsItemClickEnabled(true)?;
        list.ItemClick(|_, args| {
            let name = args
                .as_ref()
                .and_then(|a| a.ClickedItem().ok())
                .and_then(|item| item.cast::<IPropertyValue>().ok())
                .and_then(|item| item.GetString().ok());
            if let (Some(name), Some(shell)) = (name, crate::shell::Shell::current()) {
                crate::editor::open(&shell, &name.to_string());
            }
        })?
        .forget();
        // Each cell is a panel from this template, filled when WinUI shows
        // it. WinUI sets a container's content to its item, so the cell
        // lives in the template's root, which stays the panel's own.
        let template: DataTemplate = XamlReader::Load(CELL_TEMPLATE)?.cast()?;
        view.cast::<IItemsControl>()?.SetItemTemplate(&template)?;
        let grid = Rc::new(GlyphGrid {
            view,
            cells: RefCell::new(Vec::new()),
            places: RefCell::new(HashMap::new()),
            scene_of: Box::new(scene_of),
            built: RefCell::new(HashMap::new()),
            menu: MenuFlyout::new()?,
            held: RefCell::new(None),
            laid_out: Cell::new((-1, -1, 0)),
        });
        grid.build_menu()?;
        // The grid keeps its place when its width changes (`keep_place`).
        let weak = Rc::downgrade(&grid);
        grid.view
            .cast::<IFrameworkElement>()?
            .LayoutUpdated(move |_, _| {
                if let Some(grid) = weak.upgrade() {
                    grid.keep_place();
                }
            })?
            .forget();
        let weak = Rc::downgrade(&grid);
        list.ContainerContentChanging(move |_, args| {
            if let (Some(grid), Ok(args)) = (weak.upgrade(), args.ok()) {
                let _ = grid.fill(args);
            }
        })?
        .forget();
        Ok(grid)
    }

    /// Show the glyphs of `font`, in grid order, or nothing without a font.
    /// No glyph is drawn here: a cell draws its glyph when WinUI shows it.
    /// When the font holds the same glyphs in the same order as before, the
    /// list stays as it is, where the person scrolled it, and only the
    /// cells on screen whose glyph changed are drawn again.
    pub fn show(
        &self,
        font: Option<&Font>,
        overridden: &std::collections::BTreeSet<String>,
    ) -> Result<()> {
        let specs: Vec<CellSpec> = font.map_or_else(Vec::new, |font| {
            // An alternate sits beside the glyph that it stands in for; a
            // base with regional forms gets a badge with their locales.
            let forms = loveletter_font::locale_forms::bases_with_forms(font);
            ids::grid_glyphs(font)
                .into_iter()
                .map(|g| CellSpec {
                    name: g.name.clone(),
                    character: g
                        .unicodes
                        .first()
                        .map(|c| c.to_string())
                        .unwrap_or_default(),
                    text: ids::glyph_cell_text(
                        &g.name,
                        status_word(g.status),
                        overridden.contains(&g.name),
                    ),
                    placeholder: g.status == GlyphStatus::Placeholder,
                    outline_sha: outline_sha(g),
                    badge: ids::glyph_cell_badge(g, &forms),
                })
                .collect()
        });
        let same_glyphs = {
            let old = self.cells.borrow();
            old.len() == specs.len() && old.iter().zip(&specs).all(|(a, b)| a.name == b.name)
        };
        if same_glyphs {
            let changed: Vec<CellSpec> = {
                let old = self.cells.borrow();
                let built = self.built.borrow();
                old.iter()
                    .zip(&specs)
                    .filter(|(a, b)| a != b && built.contains_key(&b.name))
                    .map(|(_, b)| b.clone())
                    .collect()
            };
            *self.cells.borrow_mut() = specs;
            for spec in &changed {
                self.draw(spec)?;
            }
            return Ok(());
        }
        // The cells go before the items do: WinUI fills cells while the
        // items change, and it looks each glyph up in `cells`.
        let old: Vec<String> = self.cells.borrow().iter().map(|c| c.name.clone()).collect();
        let new: Vec<String> = specs.iter().map(|c| c.name.clone()).collect();
        crate::log::line(&format!(
            "the grid takes a new list of {} glyphs, from the top",
            specs.len()
        ));
        *self.places.borrow_mut() = specs
            .iter()
            .enumerate()
            .map(|(place, spec)| (spec.name.clone(), place))
            .collect();
        // The cells of glyphs that changed are drawn again as WinUI shows
        // them; the others keep what they show.
        {
            let mut built = self.built.borrow_mut();
            let fresh: std::collections::HashMap<&str, &CellSpec> =
                specs.iter().map(|s| (s.name.as_str(), s)).collect();
            let before: std::collections::HashMap<String, CellSpec> = self
                .cells
                .borrow()
                .iter()
                .map(|s| (s.name.clone(), s.clone()))
                .collect();
            built.retain(|name, _| {
                fresh
                    .get(name.as_str())
                    .is_some_and(|spec| before.get(name).is_some_and(|b| b == *spec))
            });
        }
        *self.cells.borrow_mut() = specs;
        let items = self.view.cast::<IItemsControl>()?.Items()?;
        // A change of a few glyphs (an alternate made, a glyph added) edits
        // the list in place, so the grid stays where the person left it, as
        // it does in the other two apps. Another font altogether is a new
        // list.
        let kept: std::collections::HashSet<&String> = old.iter().collect();
        let shared = new.iter().filter(|n| kept.contains(n)).count();
        if shared * 2 < new.len().max(old.len()) {
            self.built.borrow_mut().clear();
            items.Clear()?;
            for name in &new {
                items.Append(&PropertyValue::CreateString(name)?)?;
            }
            return Ok(());
        }
        let mut current = old;
        for (i, name) in new.iter().enumerate() {
            if current.get(i) == Some(name) {
                continue;
            }
            // Take out what stands before the glyph's place when the glyph
            // comes soon after; put the glyph in otherwise.
            match current[i.min(current.len())..]
                .iter()
                .position(|n| n == name)
            {
                Some(ahead) if ahead <= 8 => {
                    for _ in 0..ahead {
                        let gone = current.remove(i);
                        self.built.borrow_mut().remove(&gone);
                        items.RemoveAt(u32::try_from(i).unwrap_or(u32::MAX))?;
                    }
                }
                _ => {
                    current.insert(i, name.clone());
                    items.InsertAt(
                        u32::try_from(i).unwrap_or(u32::MAX),
                        &PropertyValue::CreateString(name)?,
                    )?;
                }
            }
        }
        while current.len() > new.len() {
            if let Some(gone) = current.pop() {
                self.built.borrow_mut().remove(&gone);
            }
            items.RemoveAt(u32::try_from(current.len()).unwrap_or(u32::MAX))?;
        }
        // A cell that WinUI keeps on screen and that changed is drawn now.
        let shown: Vec<CellSpec> = {
            let built = self.built.borrow();
            self.cells
                .borrow()
                .iter()
                .filter(|s| built.contains_key(&s.name))
                .cloned()
                .collect()
        };
        for spec in &shown {
            self.draw(spec)?;
        }
        Ok(())
    }

    /// Scroll the grid to the cell of `name`. With `to_top`, its row goes
    /// to the top, so that the glyphs after it (the rest of what a change
    /// added) are in view too. The grid goes on showing the glyph when its
    /// width changes afterwards (`keep_place`).
    pub fn reveal(&self, name: &str, to_top: bool) -> Result<()> {
        let Some(index) = self.places.borrow().get(name).copied() else {
            crate::log::line(&format!("the grid has no `{name}` to show"));
            return Ok(());
        };
        let (first, last, width) = self.shows();
        crate::log::line(&format!(
            "the grid scrolls to `{name}`, cell {index}; it shows cells {first} to {last}, {width} px wide"
        ));
        *self.held.borrow_mut() = Some(Held {
            name: name.to_owned(),
            to_top,
            seen: false,
        });
        self.scroll_to(index, to_top)
    }

    /// Keep the glyph that the grid was asked to show in view through a
    /// change of the grid's width. This runs after every layout of the grid.
    ///
    /// The grid keeps how far down it is scrolled, in pixels. A row of a
    /// wider grid holds more cells, so the same distance then shows other
    /// glyphs. A scroll to a glyph moves the grid in the layout after it,
    /// and that layout may come before a change of the window's width or
    /// after it. So a scroll alone does not hold.
    ///
    /// When the width changed and the glyph's cell is out of view, the grid
    /// scrolls to the cell again. Once the person has scrolled away from
    /// the glyph, the grid stops following it.
    fn keep_place(&self) {
        let now = self.shows();
        let before = self.laid_out.replace(now);
        if now == before {
            return;
        }
        let Some(held) = self.held.borrow().clone() else {
            return;
        };
        let Some(index) = self.places.borrow().get(&held.name).copied() else {
            // The glyph is gone from the font.
            *self.held.borrow_mut() = None;
            return;
        };
        let (first, last, width) = now;
        if first >= 0 && i32::try_from(index).is_ok_and(|i| (first..=last).contains(&i)) {
            if let Some(held) = self.held.borrow_mut().as_mut() {
                held.seen = true;
            }
            return;
        }
        if width == before.2 {
            // The same width, so the person scrolled or the list changed. A
            // glyph that was in view was scrolled away from. One that was
            // not in view yet is still to come: its scroll moves the grid
            // in a later layout.
            if held.seen {
                *self.held.borrow_mut() = None;
            }
            return;
        }
        crate::log::line(&format!(
            "the grid is {width} px wide, not {}, and shows cells {first} to {last}; it scrolls to `{}`, cell {index}, again",
            before.2, held.name
        ));
        let _ = self.scroll_to(index, held.to_top);
    }

    /// Ask WinUI to bring the cell at `index` into view, at the top of the
    /// grid with `to_top`. The grid moves in its next layout.
    fn scroll_to(&self, index: usize, to_top: bool) -> Result<()> {
        let item = self
            .view
            .cast::<IItemsControl>()?
            .Items()?
            .GetAt(u32::try_from(index).unwrap_or(u32::MAX))?;
        let list = self.view.cast::<IListViewBase>()?;
        if to_top {
            list.ScrollIntoViewWithAlignment(&item, ScrollIntoViewAlignment::Leading)
        } else {
            list.ScrollIntoView(&item)
        }
    }

    /// The first and the last cell in view, and the grid's width in pixels.
    fn shows(&self) -> (i32, i32, i32) {
        let panel = self
            .view
            .cast::<IItemsControl>()
            .and_then(|c| c.ItemsPanelRoot())
            .and_then(|p| p.cast::<IItemsWrapGrid>());
        let first = panel
            .as_ref()
            .map_or(-1, |p| p.FirstVisibleIndex().unwrap_or(-1));
        let last = panel
            .as_ref()
            .map_or(-1, |p| p.LastVisibleIndex().unwrap_or(-1));
        let width = self
            .view
            .cast::<IFrameworkElement>()
            .and_then(|f| f.ActualWidth())
            .unwrap_or(0.0);
        (first, last, width as i32)
    }

    /// Draw the glyph of `spec` into its cell on screen, and caption it.
    fn draw(&self, spec: &CellSpec) -> Result<()> {
        let scene = (self.scene_of)(&spec.name);
        let built = self.built.borrow();
        let Some(cell) = built.get(&spec.name) else {
            return Ok(());
        };
        cell.picture
            .show(scene, ids::outline_value(&spec.outline_sha))?;
        cell.label.SetText(&spec.text)?;
        cell.label
            .cast::<IUIElement>()?
            .SetOpacity(if spec.placeholder { 0.6 } else { 1.0 })?;
        name(&cell.label, &spec.text)?;
        // The badge follows the glyph: an alternate made or taken out, a
        // regional form added, changes it without changing the cells.
        match &spec.badge {
            Some((id, text, description)) => {
                cell.badge.SetText(text)?;
                identify_named(&cell.badge, id, text)?;
                AutomationProperties::SetHelpText(&cell.badge, description)?;
                cell.badge
                    .cast::<IUIElement>()?
                    .SetVisibility(Visibility::Visible)
            }
            None => {
                identify(&cell.badge, "")?;
                cell.badge
                    .cast::<IUIElement>()?
                    .SetVisibility(Visibility::Collapsed)
            }
        }
    }

    /// Copy Character and Copy Glyph Name. Their texts are set each time the
    /// menu opens, so that they follow the language, and each copies from
    /// the cell that the menu opened on (the flyout's target).
    fn build_menu(self: &Rc<Self>) -> Result<()> {
        let items = self.menu.Items()?;
        let copy_character = MenuFlyoutItem::new()?;
        identify(&copy_character, ids::COPY_CHARACTER)?;
        let copy_name = MenuFlyoutItem::new()?;
        identify(&copy_name, ids::COPY_GLYPH_NAME)?;
        items.Append(&copy_character)?;
        items.Append(&copy_name)?;
        let target: Rc<RefCell<Option<(String, String)>>> = Rc::default();
        let weak = Rc::downgrade(self);
        let (character_item, name_item) = (copy_character.clone(), copy_name.clone());
        let opened_on = target.clone();
        self.menu
            .cast::<IFlyoutBase>()?
            .Opening(move |_, _| {
                let _ = character_item.SetText(tr!("Copy Character"));
                let _ = name_item.SetText(tr!("Copy Glyph Name"));
                let Some(grid) = weak.upgrade() else {
                    return;
                };
                let cell = grid
                    .menu
                    .cast::<IFlyoutBase>()
                    .and_then(|f| f.Target())
                    .and_then(|t| t.cast::<IContentControl>())
                    .and_then(|c| c.Content())
                    .and_then(|item| item.cast::<IPropertyValue>())
                    .and_then(|item| item.GetString());
                let spec = cell.ok().and_then(|name| {
                    let place = grid.places.borrow().get(&name.to_string()).copied()?;
                    grid.cells.borrow().get(place).cloned()
                });
                let offered = spec.as_ref().is_some_and(|s| !s.character.is_empty());
                let _ = character_item
                    .cast::<IControl>()
                    .and_then(|c| c.SetIsEnabled(offered));
                *opened_on.borrow_mut() = spec.map(|s| (s.character, s.name));
            })?
            .forget();
        for (item, which) in [(copy_character, 0usize), (copy_name, 1usize)] {
            let target = target.clone();
            item.Click(move |_, _| {
                let Some((character, name)) = target.borrow().clone() else {
                    return;
                };
                let text = if which == 0 { character } else { name };
                if let Err(e) = crate::actions::copy_text(&text)
                    && let Some(shell) = crate::shell::Shell::current()
                {
                    shell.set_status(&format!("{}: {}", tr!("Could not copy"), e.message()));
                }
            })?
            .forget();
        }
        Ok(())
    }

    /// Fill the container that WinUI shows a glyph in, or empty one that it
    /// takes back.
    fn fill(&self, args: &ContainerContentChangingEventArgs) -> Result<()> {
        let container: SelectorItem = args.ItemContainer()?;
        let content: IContentControl = container.cast()?;
        let cell: StackPanel = content.ContentTemplateRoot()?.cast()?;
        let children = cell.cast::<IPanel>()?.Children()?;
        children.Clear()?;
        let glyph = args
            .Item()
            .and_then(|item| item.cast::<IPropertyValue>())
            .and_then(|item| item.GetString());
        if args.InRecycleQueue()? {
            // The cell is taken back: its drawing goes with it.
            if let Ok(glyph) = glyph {
                self.built.borrow_mut().remove(&glyph);
            }
            return Ok(());
        }
        let glyph = glyph?;
        let place = self.places.borrow().get(&glyph).copied();
        let spec = place.and_then(|place| self.cells.borrow().get(place).cloned());
        let Some(spec) = spec else {
            return Ok(());
        };
        identify_named(&container, &ids::glyph_cell_menu(&spec.name), &spec.name)?;
        container
            .cast::<IUIElement>()?
            .SetContextFlyout(&self.menu)?;

        let picture = Picture::new(
            &ids::glyph_cell_view(&spec.name),
            &trf!("Drawing of {}", spec.name),
        )?;
        let frame: IFrameworkElement = picture.element.cast()?;
        frame.SetWidth(CELL_WIDTH)?;
        frame.SetHeight(CELL_HEIGHT)?;

        let label = TextBlock::new()?;
        label.SetTextTrimming(TextTrimming::CharacterEllipsis)?;
        label.SetFontSize(12.0)?;
        identify(&label, &ids::glyph_cell(&spec.name))?;
        label.cast::<IFrameworkElement>()?.SetMaxWidth(CELL_WIDTH)?;

        let badge = TextBlock::new()?;
        badge.SetFontSize(10.0)?;

        children.Append(&picture.element)?;
        children.Append(&label)?;
        children.Append(&badge)?;
        self.built.borrow_mut().insert(
            spec.name.clone(),
            BuiltCell {
                picture,
                label,
                badge,
            },
        );
        self.draw(&spec)
    }
}

fn status_word(status: GlyphStatus) -> &'static str {
    match status {
        GlyphStatus::Placeholder => "placeholder",
        GlyphStatus::Derived => "derived",
        GlyphStatus::Designed => "designed",
    }
}
