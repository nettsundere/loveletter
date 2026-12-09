//! What "done" means for this font, in the brief's own words: how close to
//! the reference, how clean a review, and which scripts. The target is stored
//! in the font, so a fresh agent reads it from `prompt` and every surface
//! applies the same test.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::review::Severity;
use crate::{Error, ErrorCode, Result};

/// Weights for the distance axes, by quality name; an axis that is left out
/// has weight 1.
pub type Weights = BTreeMap<String, f64>;

/// The worst remark that a review may still contain for the font to count as
/// done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RemarkTolerance {
    /// No remark at all.
    None,
    /// Low remarks (polish) are tolerated; medium and high block.
    Low,
    /// Only high remarks block. This is the default. Level cuts and join
    /// thinning legitimately cause medium remarks on a measured stem (a stem
    /// a tenth off the pen width, for example). So a medium remark is
    /// reported but does not block.
    #[default]
    Medium,
    /// The review never blocks.
    High,
}

impl RemarkTolerance {
    /// True when a remark of this severity keeps the font from being done.
    pub fn blocks(self, severity: Severity) -> bool {
        match self {
            RemarkTolerance::None => true,
            RemarkTolerance::Low => severity != Severity::Low,
            RemarkTolerance::Medium => severity == Severity::High,
            RemarkTolerance::High => false,
        }
    }

    /// The word that the CLI accepts: `none`, `low`, `medium`, `high`.
    pub fn word(self) -> &'static str {
        match self {
            RemarkTolerance::None => "none",
            RemarkTolerance::Low => "low",
            RemarkTolerance::Medium => "medium",
            RemarkTolerance::High => "high",
        }
    }

    pub fn parse(word: &str) -> Result<Self> {
        match word {
            "none" => Ok(RemarkTolerance::None),
            "low" => Ok(RemarkTolerance::Low),
            "medium" => Ok(RemarkTolerance::Medium),
            "high" => Ok(RemarkTolerance::High),
            other => Err(Error::new(
                ErrorCode::Validation,
                format!("`{other}` is not a review tolerance"),
            )
            .with_hint(
                "Use none (no remark), low, medium or high (the worst remark still allowed).",
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Target {
    /// The largest weighted distance to the reference that still counts as
    /// done. `None` when the brief names no distance to chase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<f64>,
    /// The built font against which the distance is measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// How much each distance axis counts.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub weights: Weights,
    /// The worst review remark that the font may still have.
    #[serde(default)]
    pub review: RemarkTolerance,
    /// The lowest evenness, from 0 to 1 (`font rhythm`), that a rendered word
    /// may have for the font to count as done. `None` when the brief names no
    /// rhythm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rhythm: Option<f64>,
    /// The scripts the font must cover, by template script name (`latin`,
    /// `cyrillic`, ...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scripts: Vec<String>,
}

impl Target {
    pub fn validate(&self) -> Result<()> {
        if let Some(d) = self.distance
            && !(d.is_finite() && d >= 0.0)
        {
            return Err(
                Error::new(ErrorCode::Validation, "a target distance must be 0 or more")
                    .with_detail("distance", d),
            );
        }
        if let Some(r) = self.rhythm
            && !(r.is_finite() && (0.0..=1.0).contains(&r))
        {
            return Err(
                Error::new(ErrorCode::Validation, "a target rhythm is between 0 and 1")
                    .with_detail("rhythm", r),
            );
        }
        validate_weights(&self.weights)?;
        for script in &self.scripts {
            if crate::template::template_for_script(script).is_none() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("`{script}` is not a script a template covers"),
                )
                .with_hint(format!(
                    "Use one of: {}.",
                    crate::template::scripts().join(", ")
                )));
            }
        }
        Ok(())
    }
}

/// Check that weights name only distance axes and are never negative.
pub fn validate_weights(weights: &Weights) -> Result<()> {
    for (axis, w) in weights {
        if !crate::distance::AXES.contains(&axis.as_str()) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("`{axis}` is not a distance axis"),
            )
            .with_hint(format!(
                "Weigh one of: {}.",
                crate::distance::AXES.join(", ")
            )));
        }
        if !(w.is_finite() && *w >= 0.0) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("the weight of `{axis}` must be 0 or more"),
            )
            .with_detail("weight", *w));
        }
    }
    Ok(())
}
