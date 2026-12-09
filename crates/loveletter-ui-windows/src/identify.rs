//! The two names of every control: the identifier that the blackbox tests
//! find it by (UI Automation's `AutomationId`, which Narrator never reads),
//! and the words that Narrator reads (`Name`). A caption that follows the
//! language goes through `captions` instead.

use windows_core::*;

use crate::bindings::*;

/// Give `element` the identifier `id`.
pub fn identify<P: Param<DependencyObject>>(element: P, id: &str) -> Result<()> {
    AutomationProperties::SetAutomationId(element, id)
}

/// Give `element` the name that a screen reader reads.
pub fn name<P: Param<DependencyObject>>(element: P, words: &str) -> Result<()> {
    AutomationProperties::SetName(element, words)
}

/// Give `element` the help that a screen reader reads after its name, and
/// that its tooltip shows.
pub fn help<P: Param<DependencyObject> + Copy>(element: P, words: &str) -> Result<()> {
    AutomationProperties::SetHelpText(element, words)?;
    ToolTipService::SetToolTip(element, &PropertyValue::CreateString(words)?)
}

/// Both at once: the identifier for the tests, the words for people.
pub fn identify_named<P: Param<DependencyObject> + Copy>(
    element: P,
    id: &str,
    words: &str,
) -> Result<()> {
    identify(element, id)?;
    name(element, words)
}
