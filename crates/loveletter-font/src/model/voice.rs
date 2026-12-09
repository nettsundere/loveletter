//! The kerning voice: a designer's policy, set for each kind of pair.
//! Shipping fonts kern the same pull by fractions that differ threefold:
//! one face kerns a fifth of it between capitals, another two fifths. An
//! owner's eye may differ further still. That spread is taste, not error.
//! The measure gives every pair its pull. These few numbers set how much of
//! that pull one font kerns for each kind of pair. They are fitted from the
//! font's own hand-kerned pairs, or from a font that it should kern like.
//! Nobody tunes them by hand for all fonts at once.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, Result};

fn one() -> f64 {
    1.0
}

/// A font's kerning voice: for each kind of pair, how much of the measure's
/// own share it is kerned by. `1` on every number is the measure's own.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Voice {
    /// A capital beside a capital (A·V, L·T).
    #[serde(default = "one")]
    pub capitals: f64,
    /// A capital before a lowercase letter (T·o, V·a).
    #[serde(default = "one")]
    pub capital_lower: f64,
    /// Two lowercase letters (r·a, o·v).
    #[serde(default = "one")]
    pub lowercase: f64,
    /// A lowercase letter before a capital (a·T): rare in text, and many
    /// faces leave it alone.
    #[serde(default = "one")]
    pub lower_capital: f64,
    /// A letter beside a mark of punctuation: how deep the mark tucks under
    /// or over an overhang.
    #[serde(default = "one")]
    pub punctuation: f64,
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            capitals: 1.0,
            capital_lower: 1.0,
            lowercase: 1.0,
            lower_capital: 1.0,
            punctuation: 1.0,
        }
    }
}

/// The range a voice number may take: none at all to four times the measure.
pub const VOICE_RANGE: std::ops::RangeInclusive<f64> = 0.0..=4.0;

impl Voice {
    /// The numbers with their names, in the order they are shown.
    pub fn numbers(&self) -> [(&'static str, f64); 5] {
        [
            ("capitals", self.capitals),
            ("capital_lower", self.capital_lower),
            ("lowercase", self.lowercase),
            ("lower_capital", self.lower_capital),
            ("punctuation", self.punctuation),
        ]
    }

    pub fn validate(&self) -> Result<()> {
        for (name, v) in self.numbers() {
            if !v.is_finite() || !VOICE_RANGE.contains(&v) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("voice {name} must be between 0 and 4"),
                )
                .with_detail(name, v)
                .with_hint(
                    "1 is the measure's own; 1.3 kerns a third tighter, 0.7 a third looser, 0 leaves that kind of pair alone.",
                ));
            }
        }
        Ok(())
    }

    /// Whether this is the measure's own voice.
    pub fn is_plain(&self) -> bool {
        *self == Voice::default()
    }
}
