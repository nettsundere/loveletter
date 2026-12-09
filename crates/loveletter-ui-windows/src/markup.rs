//! Layouts as XAML markup. A view's controls and their arrangement are
//! written as markup, which WinUI reads at run time, and the code finds
//! the controls that it works with by the names that the markup gives
//! them. Markup that is read this way has no code of its own behind it, so
//! the code that loads it sets what the markup cannot know: the handlers,
//! the identifiers from `loveletter-ui-ids`, and the captions, which follow
//! the language.

use windows_core::*;

use crate::bindings::*;

/// The namespaces that every layout opens with: the controls, and `x:` for
/// the names.
pub const NAMESPACES: &str = "xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" \
     xmlns:x=\"http://schemas.microsoft.com/winfx/2006/xaml\"";

/// A dialog for a sheet. Every sheet's dialog is made here.
///
/// A Windows dialog stops at about 550 px (`ContentDialogMaxWidth`) and
/// cuts off what is wider without a sign: a table beside a picture lost its
/// caption, and Join Check lost its Close button. So the limit moves from
/// the dialog to its text. The dialog grows up to the window's width as its
/// content asks, and a line of text stays at a width that reads well
/// ([`TEXT_MEASURE`]). A dialog of text is as narrow as before; a table or a
/// picture gets the room that it needs, and no sheet sets a width of its
/// own (item 361).
pub fn dialog() -> Result<ContentDialog> {
    let dialog = ContentDialog::new()?;
    let resources = dialog.cast::<IFrameworkElement>()?.Resources()?;
    resources
        .cast::<windows_collections::IMap<IInspectable, IInspectable>>()?
        .Insert(
            &PropertyValue::CreateString("ContentDialogMaxWidth")?,
            &PropertyValue::CreateDouble(room_for_a_dialog())?,
        )?;
    let text: ResourceDictionary = load(&format!(
        r#"<ResourceDictionary {NAMESPACES}><Style TargetType="TextBlock"><Setter Property="MaxWidth" Value="{TEXT_MEASURE}"/></Style></ResourceDictionary>"#
    ))?;
    resources.MergedDictionaries()?.Append(&text)?;
    // The log says when each sheet opens and closes, so that a failing run
    // shows what the app did around the failing step (item 360).
    dialog
        .Opened(|dialog, _| crate::log::line(&format!("sheet opened: {}", title_of(&dialog))))?
        .forget();
    dialog
        .Closed(|dialog, _| crate::log::line(&format!("sheet closed: {}", title_of(&dialog))))?
        .forget();
    Ok(dialog)
}

/// The title of `dialog` for the log, or a dash when it has none in words.
fn title_of(dialog: &windows_core::Ref<ContentDialog>) -> String {
    dialog
        .as_ref()
        .and_then(|d| d.Title().ok())
        .and_then(|t| t.cast::<IPropertyValue>().ok())
        .and_then(|t| t.GetString().ok())
        .map(|t| t.to_string())
        .unwrap_or_else(|| "-".to_owned())
}

/// How wide a dialog may grow: the window's width, less a margin on each
/// side. Nothing else stops a dialog whose content stretches, and one that
/// grew past the window lost its right edge and its Close button. Without a
/// window, the dialog keeps Windows' own limit.
fn room_for_a_dialog() -> f64 {
    const WINDOWS_OWN: f64 = 548.0;
    const MARGIN: f64 = 24.0;
    crate::shell::Shell::current()
        .and_then(|shell| shell.xaml_root().ok())
        .and_then(|root| root.cast::<IXamlRoot>().ok())
        .and_then(|root| root.Size().ok())
        .map(|size| f64::from(size.width) - 2.0 * MARGIN)
        .filter(|width| *width > 0.0)
        .unwrap_or(WINDOWS_OWN)
}

/// The widest that a line of text in a dialog grows, in pixels: the width
/// of Windows' own dialogs, about 75 characters of its text.
const TEXT_MEASURE: f64 = 560.0;

/// Read `xaml` and return its root as `T`.
pub fn load<T: Interface>(xaml: &str) -> Result<T> {
    XamlReader::Load(xaml)?.cast()
}

/// The control that the markup under `root` names `name` (`x:Name`). A
/// name that the markup lacks is an error that says which name it is: a
/// missing element otherwise comes back as an empty error, "The operation
/// completed successfully", which says nothing of where.
pub fn find<R: Interface, T: Interface>(root: &R, name: &str) -> Result<T> {
    root.cast::<IFrameworkElement>()?
        .FindName(name)
        .map_err(|_| Error::new(E_FAIL, format!("the markup has no element named `{name}`")))?
        .cast()
}
