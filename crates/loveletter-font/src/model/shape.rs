use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, Result};

/// A shape drawn exactly from a few numbers rather than swept by the pen:
/// the dot that must be a true circle, the oil drop, the flame. Loveletter
/// expands it to outline contours by construction (true circular arcs,
/// tangent flanks), so it is as precise as the numbers that describe it.
/// Coordinates are font units in the glyph's space. A shape in a mark is
/// usually drawn around the origin and placed where it is used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum Shape {
    /// A filled circle.
    Circle {
        #[serde(default)]
        cx: f64,
        #[serde(default)]
        cy: f64,
        r: f64,
    },
    /// A filled ellipse, its `rx` axis turned `angle_deg` counter-clockwise
    /// from horizontal.
    Ellipse {
        #[serde(default)]
        cx: f64,
        #[serde(default)]
        cy: f64,
        rx: f64,
        ry: f64,
        #[serde(default)]
        angle_deg: f64,
    },
    /// A band of even `width` along a circular arc of centreline radius `r`,
    /// from `start_deg` to `end_deg` counter-clockwise (0° points right). A
    /// full turn is a ring: the band with its hole.
    Arc {
        #[serde(default)]
        cx: f64,
        #[serde(default)]
        cy: f64,
        r: f64,
        width: f64,
        start_deg: f64,
        end_deg: f64,
    },
    /// A drop: a true circle of radius `r` and two straight flanks tangent
    /// to it that meet at a sharp apex `apex` radii from the centre. Upright
    /// (apex up) at `angle_deg` 0; the angle turns the apex counter-clockwise.
    Drop {
        #[serde(default)]
        cx: f64,
        #[serde(default)]
        cy: f64,
        r: f64,
        #[serde(default = "default_apex")]
        apex: f64,
        #[serde(default)]
        angle_deg: f64,
    },
    /// A flame: a half-circle base of radius `r`, with one convex flank and
    /// one S-shaped flank. The flanks rise to a tip `height` radii above the
    /// centre and `lean` radii to the right (negative leans left). When
    /// `tongue` is given, the same flame at that scale, leaning the other way,
    /// is cut out of it as a hole.
    Flame {
        #[serde(default)]
        cx: f64,
        #[serde(default)]
        cy: f64,
        r: f64,
        #[serde(default = "default_flame_height")]
        height: f64,
        #[serde(default = "default_flame_lean")]
        lean: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tongue: Option<f64>,
    },
    /// A filled rectangle `width` by `height`, upright, centred on
    /// (`cx`, `cy`): the exact block a terminal's box lines and shades are
    /// built from.
    Rectangle {
        #[serde(default)]
        cx: f64,
        #[serde(default)]
        cy: f64,
        width: f64,
        height: f64,
    },
    /// A filled polygon through `points` (`[x, y]` each, in order, at least
    /// three), closed back to the first: a Powerline triangle, a diagonal
    /// band. Either winding is accepted, and the polygon is drawn
    /// counter-clockwise.
    Polygon { points: Vec<[f64; 2]> },
}

fn default_apex() -> f64 {
    2.2
}

fn default_flame_height() -> f64 {
    3.0
}

fn default_flame_lean() -> f64 {
    0.35
}

impl Shape {
    /// A plain name for the kind, as a person would say it.
    pub fn kind(&self) -> &'static str {
        match self {
            Shape::Circle { .. } => "circle",
            Shape::Ellipse { .. } => "ellipse",
            Shape::Arc { .. } => "arc",
            Shape::Drop { .. } => "drop",
            Shape::Flame { .. } => "flame",
            Shape::Rectangle { .. } => "rectangle",
            Shape::Polygon { .. } => "polygon",
        }
    }

    /// Slide the shape sideways by `shift`, as spacing slides a glyph.
    /// The new position stays on the outline grid
    /// ([`crate::stored_outline::on_grid`]), as a drawing would.
    pub fn shift_x(&mut self, shift: f64) {
        match self {
            Shape::Circle { cx, .. }
            | Shape::Ellipse { cx, .. }
            | Shape::Arc { cx, .. }
            | Shape::Drop { cx, .. }
            | Shape::Flame { cx, .. }
            | Shape::Rectangle { cx, .. } => {
                *cx = crate::stored_outline::on_grid(*cx + shift);
            }
            Shape::Polygon { points } => {
                for p in points {
                    p[0] = crate::stored_outline::on_grid(p[0] + shift);
                }
            }
        }
    }

    /// Slide the shape up by `shift` (down when it is negative), as
    /// [`Shape::shift_x`] slides it sideways.
    pub fn shift_y(&mut self, shift: f64) {
        match self {
            Shape::Circle { cy, .. }
            | Shape::Ellipse { cy, .. }
            | Shape::Arc { cy, .. }
            | Shape::Drop { cy, .. }
            | Shape::Flame { cy, .. }
            | Shape::Rectangle { cy, .. } => {
                *cy = crate::stored_outline::on_grid(*cy + shift);
            }
            Shape::Polygon { points } => {
                for p in points {
                    p[1] = crate::stored_outline::on_grid(p[1] + shift);
                }
            }
        }
    }

    /// The kind and its numbers in the order that the apps' Marks sheet lists
    /// them: circle `[r]`, ellipse `[rx, ry, angle]`, arc `[r, width, start,
    /// end]`, drop `[r, apex, angle]`, flame `[r, height, lean, tongue]`,
    /// rectangle `[width, height]`; a polygon has none. The centre is not
    /// among them, because a mark is drawn about its origin.
    pub fn params(&self) -> (&'static str, [Option<f64>; 4]) {
        match *self {
            Shape::Circle { r, .. } => ("circle", [Some(r), None, None, None]),
            Shape::Ellipse {
                rx, ry, angle_deg, ..
            } => ("ellipse", [Some(rx), Some(ry), Some(angle_deg), None]),
            Shape::Arc {
                r,
                width,
                start_deg,
                end_deg,
                ..
            } => (
                "arc",
                [Some(r), Some(width), Some(start_deg), Some(end_deg)],
            ),
            Shape::Drop {
                r, apex, angle_deg, ..
            } => ("drop", [Some(r), Some(apex), Some(angle_deg), None]),
            Shape::Flame {
                r,
                height,
                lean,
                tongue,
                ..
            } => ("flame", [Some(r), Some(height), Some(lean), tongue]),
            Shape::Rectangle { width, height, .. } => {
                ("rectangle", [Some(width), Some(height), None, None])
            }
            // A polygon is defined by its points, which four numbers cannot hold.
            Shape::Polygon { .. } => ("polygon", [None; 4]),
        }
    }

    /// A shape of `kind` from the numbers that `params` lists, keeping the
    /// centre of `previous` (the origin when there is none). A number left out
    /// takes the kind's usual value where it has one. A missing radius is
    /// refused.
    pub fn with_params(kind: &str, p: [Option<f64>; 4], previous: Option<&Shape>) -> Result<Shape> {
        let (cx, cy) = previous.map_or((0.0, 0.0), |s| s.centre());
        let need = |v: Option<f64>, what: &str| {
            v.ok_or_else(|| {
                Error::new(
                    ErrorCode::Validation,
                    format!("the {kind} needs its {what}"),
                )
                .with_hint("Fill in every number the shape uses.")
            })
        };
        let shape = match kind {
            "circle" => Shape::Circle {
                cx,
                cy,
                r: need(p[0], "radius")?,
            },
            "ellipse" => Shape::Ellipse {
                cx,
                cy,
                rx: need(p[0], "radius")?,
                ry: need(p[1], "second radius")?,
                angle_deg: p[2].unwrap_or(0.0),
            },
            "arc" => Shape::Arc {
                cx,
                cy,
                r: need(p[0], "radius")?,
                width: need(p[1], "width")?,
                start_deg: p[2].unwrap_or(0.0),
                end_deg: p[3].unwrap_or(360.0),
            },
            "drop" => Shape::Drop {
                cx,
                cy,
                r: need(p[0], "radius")?,
                apex: p[1].unwrap_or_else(default_apex),
                angle_deg: p[2].unwrap_or(0.0),
            },
            "flame" => Shape::Flame {
                cx,
                cy,
                r: need(p[0], "radius")?,
                height: p[1].unwrap_or_else(default_flame_height),
                lean: p[2].unwrap_or_else(default_flame_lean),
                tongue: p[3],
            },
            "rectangle" => Shape::Rectangle {
                cx,
                cy,
                width: need(p[0], "width")?,
                height: need(p[1], "height")?,
            },
            other => {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("there is no shape kind `{other}`"),
                )
                .with_hint("Use circle, ellipse, arc, drop, flame or rectangle; a polygon is given by its points with `glyph set-shapes`."));
            }
        };
        shape.validate()?;
        Ok(shape)
    }

    /// Where the shape is centred: a polygon's centre is the middle of its
    /// points' bounds.
    pub fn centre(&self) -> (f64, f64) {
        match self {
            Shape::Circle { cx, cy, .. }
            | Shape::Ellipse { cx, cy, .. }
            | Shape::Arc { cx, cy, .. }
            | Shape::Drop { cx, cy, .. }
            | Shape::Flame { cx, cy, .. }
            | Shape::Rectangle { cx, cy, .. } => (*cx, *cy),
            Shape::Polygon { points } => {
                let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                for [x, y] in points {
                    x0 = x0.min(*x);
                    y0 = y0.min(*y);
                    x1 = x1.max(*x);
                    y1 = y1.max(*y);
                }
                if points.is_empty() {
                    (0.0, 0.0)
                } else {
                    ((x0 + x1) / 2.0, (y0 + y1) / 2.0)
                }
            }
        }
    }

    pub fn validate(&self) -> Result<()> {
        let finite = |v: &[f64]| v.iter().all(|x| x.is_finite());
        let refuse = |message: &str, hint: &str| {
            Err(Error::new(ErrorCode::Validation, message.to_owned()).with_hint(hint.to_owned()))
        };
        match *self {
            Shape::Rectangle {
                cx,
                cy,
                width,
                height,
            } => {
                if !finite(&[cx, cy, width, height]) || width <= 0.0 || height <= 0.0 {
                    return refuse(
                        "a rectangle needs a width and a height greater than 0",
                        "Give `width` and `height`, e.g. {\"kind\":\"rectangle\",\"cx\":300,\"cy\":250,\"width\":600,\"height\":80}.",
                    );
                }
            }
            Shape::Polygon { ref points } => {
                let area = polygon_area(points);
                if points.len() < 3 || !points.iter().all(|p| finite(p)) || area.abs() < 1e-9 {
                    return refuse(
                        "a polygon needs at least three points that enclose an area",
                        "Give `points` as [x, y] pairs, e.g. {\"kind\":\"polygon\",\"points\":[[0,0],[600,250],[0,500]]}.",
                    );
                }
            }
            Shape::Circle { cx, cy, r } => {
                if !finite(&[cx, cy, r]) || r <= 0.0 {
                    return refuse(
                        "a circle needs a radius greater than 0",
                        "Give `r`, e.g. {\"kind\":\"circle\",\"r\":40}.",
                    );
                }
            }
            Shape::Ellipse {
                cx,
                cy,
                rx,
                ry,
                angle_deg,
            } => {
                if !finite(&[cx, cy, rx, ry, angle_deg]) || rx <= 0.0 || ry <= 0.0 {
                    return refuse(
                        "an ellipse needs two radii greater than 0",
                        "Give `rx` and `ry`, e.g. {\"kind\":\"ellipse\",\"rx\":60,\"ry\":40}.",
                    );
                }
            }
            Shape::Arc {
                cx,
                cy,
                r,
                width,
                start_deg,
                end_deg,
            } => {
                if !finite(&[cx, cy, r, width, start_deg, end_deg])
                    || width <= 0.0
                    || r - width / 2.0 <= 0.0
                {
                    return refuse(
                        "an arc needs a width greater than 0 and narrower than twice its radius",
                        "Give `r` for the centreline and `width` for the band, e.g. {\"kind\":\"arc\",\"r\":100,\"width\":30,\"start_deg\":0,\"end_deg\":180}.",
                    );
                }
                if (end_deg - start_deg).abs() < 1e-9 {
                    return refuse(
                        "an arc needs different start and end angles",
                        "Use end_deg = start_deg + 360 for a full ring.",
                    );
                }
            }
            Shape::Drop {
                cx,
                cy,
                r,
                apex,
                angle_deg,
            } => {
                if !finite(&[cx, cy, r, apex, angle_deg]) || r <= 0.0 {
                    return refuse(
                        "a drop needs a radius greater than 0",
                        "Give `r`, e.g. {\"kind\":\"drop\",\"r\":45}.",
                    );
                }
                if apex <= 1.0 {
                    return refuse(
                        "a drop's apex must lie outside its circle (apex greater than 1)",
                        "Use an apex ratio such as 2.2: the tip 2.2 radii from the centre.",
                    );
                }
            }
            Shape::Flame {
                cx,
                cy,
                r,
                height,
                lean,
                tongue,
            } => {
                if !finite(&[cx, cy, r, height, lean]) || r <= 0.0 {
                    return refuse(
                        "a flame needs a radius greater than 0",
                        "Give `r`, e.g. {\"kind\":\"flame\",\"r\":40}.",
                    );
                }
                if height <= 1.0 {
                    return refuse(
                        "a flame's tip must rise above its base (height greater than 1)",
                        "Use a height ratio such as 3: the tip 3 radii above the centre.",
                    );
                }
                if let Some(t) = tongue
                    && !(t.is_finite() && t > 0.0 && t < 0.8)
                {
                    return refuse(
                        "a flame's tongue must be between 0 and 0.8 of the flame",
                        "Use a tongue such as 0.42, or leave it out for a solid flame.",
                    );
                }
            }
        }
        Ok(())
    }
}

/// The signed area that a polygon encloses: positive when its points run
/// counter-clockwise (y up).
pub fn polygon_area(points: &[[f64; 2]]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

/// The glyph that a mark lives in. Marks are glyphs that the font owns and
/// places by reference (a component), so every use follows the mark.
pub fn mark_glyph_name(mark: &str) -> String {
    format!("{MARK_PREFIX}{mark}")
}

/// The mark that a glyph holds, when it is a mark's glyph.
pub fn mark_of_glyph(glyph: &str) -> Option<&str> {
    glyph.strip_prefix(MARK_PREFIX).filter(|m| !m.is_empty())
}

/// Mark glyphs start with an underscore. Font tools use this convention for
/// a glyph that is only ever placed inside others.
pub const MARK_PREFIX: &str = "_mark.";
