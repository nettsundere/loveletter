//! Settings: the language of the app's text, as a page of the window with
//! a Back button, as Windows apps have it. The page writes the same
//! `settings.json` that `loveletter settings set language` writes, and the
//! shell re-reads that file on every tick, so a change from either side
//! shows at once.
//!
//! The page is a layer over the window's content, so that the content stays
//! in the accessibility tree as data (its raw view) while the page shows;
//! a screen reader reads the page alone, and the keyboard reaches the page
//! alone, because the content under it is disabled meanwhile.

use std::cell::Cell;
use std::rc::Rc;

use loveletter_font::{Language, Settings};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_collections::IMap;
use windows_core::*;

use crate::bindings::*;
use crate::captions::Captions;
use crate::identify::identify;
use crate::shell::Shell;

/// The Settings page.
#[derive(Debug)]
pub struct SettingsPage {
    /// The layer to put over the window's content: a pane in the
    /// accessibility tree, with the page's identifier and name.
    pub pane: UserControl,
    language: ComboBox,
    /// Set while the page fills the list, so that the filling is not taken
    /// for a choice.
    filling: Cell<bool>,
}

/// The brush of a page's background: the theme's own, so the layer follows
/// light and dark mode; a plain colour of the theme when the theme has no
/// such brush.
pub(crate) fn page_background(layer: &Grid) -> Result<Brush> {
    let themed = Application::Current()
        .and_then(|a| a.Resources())
        .and_then(|r| r.cast::<IMap<IInspectable, IInspectable>>())
        .and_then(|r| {
            r.Lookup(&PropertyValue::CreateString(
                "ApplicationPageBackgroundThemeBrush",
            )?)
        })
        .and_then(|b| b.cast::<Brush>());
    if let Ok(brush) = themed {
        return Ok(brush);
    }
    let dark = layer.cast::<IFrameworkElement>()?.ActualTheme()? == ElementTheme::Dark;
    let shade = if dark { 0x20 } else { 0xf3 };
    SolidColorBrush::CreateInstanceWithColor(Color {
        a: 0xff,
        r: shade,
        g: shade,
        b: shade,
    })?
    .cast()
}

impl SettingsPage {
    pub fn new(shell: &Rc<Shell>, captions: &Captions) -> Result<SettingsPage> {
        let layer: Grid = crate::markup::load(&format!(
            r#"<Grid {namespaces}>
  <Grid.RowDefinitions>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="*"/>
  </Grid.RowDefinitions>
  <!-- The header: Back, and the page's title. -->
  <StackPanel Grid.Row="0" Orientation="Horizontal" Spacing="12" Margin="16,12,16,12">
    <Button x:Name="Back">
      <!-- The Back glyph of Segoe Fluent Icons. -->
      <TextBlock FontFamily="Segoe Fluent Icons" Text="&#xE72B;"/>
    </Button>
    <TextBlock x:Name="Title" FontSize="24" FontWeight="SemiBold" VerticalAlignment="Center"/>
  </StackPanel>
  <!-- The language: System, then each language by its own name. -->
  <StackPanel Grid.Row="1" Spacing="8" Margin="16,8,16,8">
    <TextBlock x:Name="LanguageLabel"/>
    <ComboBox x:Name="Language" MinWidth="240"/>
    <TextBlock x:Name="LanguageNote" TextWrapping="Wrap" Opacity="0.7"/>
  </StackPanel>
</Grid>"#,
            namespaces = crate::markup::NAMESPACES
        ))?;
        layer
            .cast::<IPanel>()?
            .SetBackground(&page_background(&layer)?)?;
        let pane = crate::picture::pane(ids::SETTINGS_WINDOW, tr!("Settings"), &layer.cast()?)?;
        captions.name(&pane, || tr!("Settings").to_owned())?;
        pane.cast::<IUIElement>()?
            .SetVisibility(Visibility::Collapsed)?;

        // What the markup cannot know: the identifiers, the handlers, and
        // the captions, which follow the language.
        let back: Button = crate::markup::find(&layer, "Back")?;
        identify(&back, ids::SETTINGS_BACK)?;
        captions.name(&back, || tr!("Back").to_owned())?;
        let weak = Rc::downgrade(shell);
        back.cast::<IButtonBase>()?
            .Click(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    shell.close_settings();
                }
            })?
            .forget();
        let title: TextBlock = crate::markup::find(&layer, "Title")?;
        captions.text(&title, || tr!("Settings").to_owned())?;
        let label: TextBlock = crate::markup::find(&layer, "LanguageLabel")?;
        captions.text(&label, || tr!("Language").to_owned())?;
        let language: ComboBox = crate::markup::find(&layer, "Language")?;
        identify(&language, ids::SETTINGS_LANGUAGE)?;
        captions.name(&language, || tr!("Language").to_owned())?;
        let note: TextBlock = crate::markup::find(&layer, "LanguageNote")?;
        captions.text(&note, || {
            tr!("The app speaks the system's language unless you choose one here.").to_owned()
        })?;

        let page = SettingsPage {
            pane,
            language,
            filling: Cell::new(false),
        };
        page.refill()?;

        let weak = Rc::downgrade(shell);
        let combo = page.language.clone();
        page.language
            .cast::<ISelector>()?
            .SelectionChanged(move |_, _| {
                let Some(shell) = weak.upgrade() else {
                    return;
                };
                if shell.settings_filling() {
                    return;
                }
                let index = combo
                    .cast::<ISelector>()
                    .and_then(|s| s.SelectedIndex())
                    .unwrap_or(0);
                let chosen = usize::try_from(index)
                    .ok()
                    .and_then(|i| i.checked_sub(1))
                    .and_then(|i| Language::ALL.get(i).copied());
                let _ = Settings::update(|s| s.language = chosen);
                shell.follow_language();
            })?
            .forget();
        Ok(page)
    }

    /// Fill the list in the current language and show the saved choice.
    pub fn refill(&self) -> Result<()> {
        self.filling.set(true);
        let result = (|| {
            let items = self.language.cast::<IItemsControl>()?.Items()?;
            items.Clear()?;
            items.Append(&PropertyValue::CreateString(tr!("System"))?)?;
            for language in Language::ALL {
                items.Append(&PropertyValue::CreateString(language.own_name())?)?;
            }
            let chosen = Settings::load().language;
            let index = chosen
                .and_then(|c| Language::ALL.iter().position(|l| *l == c))
                .map_or(0, |i| i as i32 + 1);
            self.language.cast::<ISelector>()?.SetSelectedIndex(index)
        })();
        self.filling.set(false);
        result
    }

    /// Whether the page is filling its list right now.
    pub fn filling(&self) -> bool {
        self.filling.get()
    }

    pub fn show(&self) -> Result<()> {
        self.pane
            .cast::<IUIElement>()?
            .SetVisibility(Visibility::Visible)
    }

    pub fn hide(&self) -> Result<()> {
        self.pane
            .cast::<IUIElement>()?
            .SetVisibility(Visibility::Collapsed)
    }
}
