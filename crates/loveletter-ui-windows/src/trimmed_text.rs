//! A line of text that never asks for more room than its place has. Where
//! the place is too narrow, Windows cuts the text and ends it with an
//! ellipsis (the markup sets `TextTrimming`). While the text is cut, a
//! tooltip shows the whole of it. Narrator reads the whole text either way:
//! the name of a text block is its text, cut or not.

use windows_core::*;

use crate::bindings::*;

/// A text block whose tooltip follows its text while Windows cuts it.
#[derive(Debug)]
pub struct TrimmedText {
    block: TextBlock,
}

impl TrimmedText {
    /// Take over `block`, which the markup made with `TextTrimming` set.
    pub fn new(block: TextBlock) -> Result<TrimmedText> {
        // Windows says when it starts or stops cutting the text: after a
        // new text, or after the window changed its width.
        block
            .IsTextTrimmedChanged(|block, _| {
                if let Some(block) = block.as_ref() {
                    let _ = show_whole_while_cut(block);
                }
            })?
            .forget();
        Ok(TrimmedText { block })
    }

    /// The text block itself, for its place in the layout.
    pub fn block(&self) -> &TextBlock {
        &self.block
    }

    /// The whole text, cut or not.
    pub fn text(&self) -> String {
        self.block.Text().unwrap_or_default()
    }

    /// Show `text`. A text that Windows goes on cutting changes its tooltip
    /// here, because Windows reports only the start and the end of a cut.
    pub fn set_text(&self, text: &str) -> Result<()> {
        self.block.SetText(text)?;
        show_whole_while_cut(&self.block)
    }
}

/// Give `block` a tooltip with its whole text while Windows cuts the text,
/// and no tooltip while all of it shows.
fn show_whole_while_cut(block: &TextBlock) -> Result<()> {
    if block.IsTextTrimmed()? {
        ToolTipService::SetToolTip(block, &PropertyValue::CreateString(&block.Text()?)?)
    } else {
        block
            .cast::<IDependencyObject>()?
            .ClearValue(&ToolTipService::ToolTipProperty()?)
    }
}
