//! Color glyphs: a glyph drawn as layers, each a filled shape in a colour.
//! Monochrome glyphs have no layers; an emoji is a few overlapping layers.
//! COLR v0 paints this model as flat coloured shapes, and COLR v1 gradients
//! build on it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Contour;
use crate::{Error, ErrorCode, Result};

/// An RGBA colour. Red, green, blue and alpha are 0 to 255; 255 alpha is
/// opaque.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Color = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const WHITE: Color = Color {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };

    /// A colour from `#RRGGBB` or `#RRGGBBAA`.
    pub fn from_hex(hex: &str) -> Option<Color> {
        let h = hex.strip_prefix('#')?;
        let (rgb, alpha) = match h.len() {
            6 => (h, 255),
            8 => (&h[..6], u8::from_str_radix(&h[6..], 16).ok()?),
            _ => return None,
        };
        Some(Color {
            r: u8::from_str_radix(&rgb[0..2], 16).ok()?,
            g: u8::from_str_radix(&rgb[2..4], 16).ok()?,
            b: u8::from_str_radix(&rgb[4..6], 16).ok()?,
            a: alpha,
        })
    }

    /// The colour as a `#RRGGBB` or `#RRGGBBAA` string.
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }
}

/// A straight run of colour across a layer, in glyph units: the layer's own
/// colour at `(x0, y0)` becomes `color` at `(x1, y1)`, mixed evenly between
/// the two points and held past them. A COLR v1 linear gradient paints two
/// stops on one line, and both native canvases draw that in one call.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Gradient {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    /// The colour at the far end. The near end is the layer's own colour, so
    /// a reader that paints only flat colour shows the gradient's start.
    pub color: Color,
}

impl Gradient {
    /// A gradient is a line: its ends must be finite and apart.
    pub fn validate(&self) -> Result<()> {
        let finite = [self.x0, self.y0, self.x1, self.y1]
            .iter()
            .all(|v| v.is_finite());
        if !finite || (self.x0 == self.x1 && self.y0 == self.y1) {
            return Err(Error::new(
                ErrorCode::Validation,
                "a gradient runs between two different points",
            )
            .with_hint("Give the gradient a start and an end that differ, in glyph units."));
        }
        Ok(())
    }
}

/// One colour of a colour glyph: a filled shape (the layer's outline) in a
/// colour. Layers are painted in order, so later layers sit on earlier ones.
/// A layer may blend its colour into another across a `gradient`. `alpha`
/// fades the whole layer (1 is opaque) on top of the colour's own alpha.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ColorLayer {
    pub color: Color,
    pub outline: Vec<Contour>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Gradient>,
    #[serde(default = "opaque", skip_serializing_if = "is_opaque")]
    pub alpha: f64,
}

fn opaque() -> f64 {
    1.0
}

fn is_opaque(alpha: &f64) -> bool {
    *alpha == 1.0
}

impl ColorLayer {
    /// A flat, opaque layer: the shape in one colour.
    pub fn solid(color: Color, outline: Vec<Contour>) -> ColorLayer {
        ColorLayer {
            color,
            outline,
            gradient: None,
            alpha: 1.0,
        }
    }

    /// The layer's colour at its near end with `alpha` folded in: what a
    /// surface paints where the gradient starts, or everywhere without one.
    pub fn start_color(&self) -> Color {
        self.faded(self.color)
    }

    /// The colour at the far end of the gradient, or the start colour again
    /// for a flat layer.
    pub fn end_color(&self) -> Color {
        self.faded(self.gradient.map_or(self.color, |g| g.color))
    }

    fn faded(&self, color: Color) -> Color {
        Color {
            a: (f64::from(color.a) * self.alpha.clamp(0.0, 1.0)).round() as u8,
            ..color
        }
    }

    pub fn validate(&self) -> Result<()> {
        if !(0.0..=1.0).contains(&self.alpha) {
            return Err(Error::new(
                ErrorCode::Validation,
                "a layer's alpha is between 0 (clear) and 1 (opaque)",
            ));
        }
        if let Some(g) = &self.gradient {
            g.validate()?;
        }
        for c in &self.outline {
            c.path.to_bezpath()?;
        }
        Ok(())
    }
}
