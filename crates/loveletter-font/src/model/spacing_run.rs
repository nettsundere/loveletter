//! How the sidebearings of a font were last set as a whole. The font keeps the rule that
//! `font space` used to space every glyph. A rebuild that draws the letters again also
//! spaces them again by this rule; it does not copy sidebearings measured on the old
//! drawings. The review measures the white space of each glyph against this rule, not
//! against the default rule.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, Result};

/// One run of `font space` over the whole font, with the settings that were asked for.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpacingRun {
    /// The sidebearing a straight stem gets, as a fraction of the pen width.
    pub tightness: f64,
}

impl SpacingRun {
    /// Checks that `font space` could have made this run.
    pub fn validate(&self) -> Result<()> {
        if !(self.tightness.is_finite() && self.tightness > 0.0) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "a spacing tightness is a positive fraction of the pen, not {}",
                    self.tightness
                ),
            )
            .with_hint(
                "Run `font space --tightness 0.6` (the default) or another positive value.",
            ));
        }
        Ok(())
    }
}
