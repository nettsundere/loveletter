//! How a font's kerning follows its shapes. The font keeps a record of how
//! `kern auto` last kerned the whole font. Every later change that moves ink
//! or changes the kerning policy then kerns what it affects again, in the
//! same way and inside the same history entry. A font without this record
//! keeps its table as it is.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, Result};

/// The largest number of the person's own words that a run keeps: the size
/// of the shipped lists. For a longer text, the run keeps its most frequent words.
pub const OWN_WORDS_MOST: usize = 3000;

/// One whole-font `kern auto` run, as it was asked for.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutoKerning {
    /// Measure against flat stems this many pen widths apart (each side)
    /// instead of the font's own stems.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tightness: Option<f64>,
    /// Keep only the pairs that occur in the words people read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub words: bool,
    /// The person's own words with their counts, read in addition to the
    /// lists (or in their place, for a script without a list).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_words: Vec<(String, u32)>,
    /// The version of the measure that made the font's table (see
    /// `KERN_MEASURE`), or 0 for a table made before versions were kept.
    /// While it differs from this tool's version, the table stays as it is
    /// until `kern auto` kerns the font again.
    #[serde(default, skip_serializing_if = "made_before_versions")]
    pub measure: u32,
}

fn made_before_versions(measure: &u32) -> bool {
    *measure == 0
}

impl AutoKerning {
    /// A run over the whole font with this tool's measure. The person's own
    /// words imply trimming to words. Only the [`OWN_WORDS_MOST`] most
    /// frequent words are kept: the more frequent first, and in alphabetical
    /// order among equals. So this run and every later one read the same words.
    pub fn new(tightness: Option<f64>, words: bool, own_words: &[(String, u32)]) -> AutoKerning {
        let mut own: Vec<(String, u32)> = own_words.to_vec();
        own.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        own.truncate(OWN_WORDS_MOST);
        AutoKerning {
            tightness,
            words: words || !own.is_empty(),
            own_words: own,
            measure: crate::spacing::KERN_MEASURE,
        }
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(t) = self.tightness
            && !(t.is_finite() && t > 0.0)
        {
            return Err(Error::new(
                ErrorCode::Validation,
                "kerning tightness must be a number above 0",
            )
            .with_detail("tightness", t)
            .with_hint(
                "Pass how many pen widths apart two flat stems stand, each side: 0.6 is the default spacing.",
            ));
        }
        Ok(())
    }
}
