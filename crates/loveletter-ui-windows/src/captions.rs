//! Captions that follow the language. A control registers how its caption
//! is read (`tr!`) and how it is set; the caption is set at once and again
//! whenever the language changes, from Settings or from the CLI, so that
//! no window needs to be built again.

use std::cell::RefCell;

use windows_core::*;

use crate::bindings::*;

type Text = Box<dyn Fn() -> String>;
type Set = Box<dyn Fn(&str) -> Result<()>>;

/// Every caption that was registered, in the order of registration.
#[derive(Default)]
pub struct Captions {
    items: RefCell<Vec<(Text, Set)>>,
}

impl std::fmt::Debug for Captions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Captions({})", self.items.borrow().len())
    }
}

impl Captions {
    /// Set the caption now with `text`, and again on every [`Captions::apply_all`].
    pub fn add(
        &self,
        text: impl Fn() -> String + 'static,
        set: impl Fn(&str) -> Result<()> + 'static,
    ) -> Result<()> {
        set(&text())?;
        self.items
            .borrow_mut()
            .push((Box::new(text), Box::new(set)));
        Ok(())
    }

    /// Set every caption again, in the current language.
    pub fn apply_all(&self) {
        for (text, set) in self.items.borrow().iter() {
            let _ = set(&text());
        }
    }

    /// The text of a text block.
    pub fn text(&self, block: &TextBlock, text: impl Fn() -> String + 'static) -> Result<()> {
        let block = block.clone();
        self.add(text, move |t| block.SetText(t))
    }

    /// The name that a screen reader reads for an element.
    pub fn name<E>(&self, element: &E, text: impl Fn() -> String + 'static) -> Result<()>
    where
        E: Clone + 'static,
        for<'a> &'a E: Param<DependencyObject>,
    {
        let element = element.clone();
        self.add(text, move |t| AutomationProperties::SetName(&element, t))
    }

    /// The hint that a screen reader reads after an element's name.
    pub fn help<E>(&self, element: &E, text: impl Fn() -> String + 'static) -> Result<()>
    where
        E: Clone + 'static,
        for<'a> &'a E: Param<DependencyObject>,
    {
        let element = element.clone();
        self.add(text, move |t| {
            AutomationProperties::SetHelpText(&element, t)
        })
    }

    /// The caption on a button or a check box.
    pub fn content<C>(&self, control: &C, text: impl Fn() -> String + 'static) -> Result<()>
    where
        C: Interface,
    {
        let control: IContentControl = control.cast()?;
        self.add(text, move |t| {
            control.SetContent(&PropertyValue::CreateString(t)?)
        })
    }

    /// The placeholder of a text box.
    pub fn placeholder(&self, field: &TextBox, text: impl Fn() -> String + 'static) -> Result<()> {
        let field = field.clone();
        self.add(text, move |t| field.SetPlaceholderText(t))
    }

    /// The title of a menu of the menu bar.
    pub fn menu_title(
        &self,
        menu: &MenuBarItem,
        text: impl Fn() -> String + 'static,
    ) -> Result<()> {
        let menu = menu.clone();
        self.add(text, move |t| menu.SetTitle(t))
    }

    /// The text of a menu item.
    pub fn menu_text(
        &self,
        item: &MenuFlyoutItem,
        text: impl Fn() -> String + 'static,
    ) -> Result<()> {
        let item = item.clone();
        self.add(text, move |t| item.SetText(t))
    }

    /// The text of a submenu.
    pub fn submenu_text(
        &self,
        item: &MenuFlyoutSubItem,
        text: impl Fn() -> String + 'static,
    ) -> Result<()> {
        let item = item.clone();
        self.add(text, move |t| item.SetText(t))
    }
}
