//! A family from one set of skeletons: the masters share every stroke and
//! differ in style. Axes state where the masters sit. The font's own style is
//! the default master, at the default of every axis.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Style;
use crate::{Error, ErrorCode, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Axis {
    /// The name that locations use, for example `Weight`.
    pub name: String,
    /// The four-letter OpenType tag, for example `wght`.
    pub tag: String,
    pub minimum: f64,
    pub default: f64,
    pub maximum: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Master {
    pub name: String,
    /// The value on each axis, by axis name, in user coordinates.
    pub location: BTreeMap<String, f64>,
    /// The style that this master is drawn with; the skeletons are the font's.
    pub style: Style,
}

impl Axis {
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(Error::new(ErrorCode::Validation, "an axis needs a name"));
        }
        if self.tag.len() != 4 || !self.tag.is_ascii() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("axis `{}`: the tag must be four ASCII letters", self.name),
            )
            .with_hint("Registered tags include wght, wdth, opsz, ital, slnt."));
        }
        if !(self.minimum <= self.default && self.default <= self.maximum) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("axis `{}`: need minimum <= default <= maximum", self.name),
            ));
        }
        Ok(())
    }
}

impl Master {
    /// A master must sit on every axis, inside its range.
    pub fn validate(&self, axes: &[Axis]) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(Error::new(ErrorCode::Validation, "a master needs a name"));
        }
        self.style.validate()?;
        for axis in axes {
            let Some(v) = self.location.get(&axis.name) else {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!(
                        "master `{}` has no value on axis `{}`",
                        self.name, axis.name
                    ),
                ));
            };
            if !(axis.minimum <= *v && *v <= axis.maximum) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!(
                        "master `{}`: {} is outside axis `{}` ({}..{})",
                        self.name, v, axis.name, axis.minimum, axis.maximum
                    ),
                ));
            }
        }
        for name in self.location.keys() {
            if !axes.iter().any(|a| &a.name == name) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!(
                        "master `{}` names an axis `{name}` the font does not have",
                        self.name
                    ),
                )
                .with_hint("Run `font set-axes` first."));
            }
        }
        Ok(())
    }
}
