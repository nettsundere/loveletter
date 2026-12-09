//! Borrowing a glyph from another font. The copy takes the whole glyph, not
//! only its outline: the strokes, exact shapes, anchors, colour layers, and
//! the parts and marks that it is built from. Each of these is mapped zone
//! by zone onto this font's lines (baseline, x-height, cap height, ascender,
//! descender) and drawn with this font's pen. So a б taken from the 1707
//! civil type sits on this font's x-height at this font's weight.
//!
//! A part is a reference by name, and in the other font the name refers to
//! a glyph of that font. The copy still keeps the part as a reference, and
//! looks the name up in this font. Where this font has a glyph of that name
//! (the `E` of `Eacute`), the copy places this font's own glyph, so the É
//! follows this font's E. Where it has none, that glyph is copied too, in
//! the same way, so the reference never points at nothing. Nothing is
//! flattened and nothing is dropped.

use kurbo::Point;
use schemars::JsonSchema;
use serde::Serialize;

use crate::model::{
    Anchor, ColorLayer, Component, Contour, Font, Glyph, GlyphStatus, Gradient, MARK_PREFIX, Shape,
    SvgPath,
};
use crate::ops::Op;
use crate::zones::{Case, GlyphZones, map_path};
use crate::{Error, ErrorCode, Result};

/// What `copy_glyph` would do: one op that adds or replaces the glyph,
/// together with any part that is copied with it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Copied {
    /// The op to execute: one undo step for the glyph and every part that
    /// came with it.
    #[serde(skip)]
    pub op: Op,
    /// The name the copy has in this font.
    pub glyph: String,
    /// True when the font already had a glyph of that name; undo brings it back.
    pub replaced: bool,
    /// How much larger the glyph is in this font, measured at its main zone
    /// (the x-height for a lowercase letter, the cap height otherwise).
    pub scale: f64,
    /// Parts and marks that the copy is built from and that this font did
    /// not have. They were copied too, under their own names, each part
    /// before the glyphs that place it.
    pub brought_along: Vec<String>,
    /// Parts and marks that the copy is built from and that this font
    /// already had. The copy places this font's own glyphs, so it follows
    /// them.
    pub placed_from_this_font: Vec<String>,
}

/// Borrow `name` from `source` into `target`, as `as_name` when given.
/// Errors name the source by `source_label` (its path, for example).
pub fn copy_glyph(
    target: &Font,
    source: &Font,
    source_label: &str,
    name: &str,
    as_name: Option<&str>,
) -> Result<Copied> {
    let Some(from) = source.glyphs.get(name) else {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("{source_label} has no glyph `{name}`"),
        )
        .with_detail("glyph", name)
        .with_hint("Run `font glyphs` on that font to see the names it has."));
    };
    if from.strokes.is_empty() && from.shapes.is_empty() && from.components.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "glyph `{name}` in {source_label} has no strokes to borrow, and no parts or shapes"
            ),
        )
        .with_detail("glyph", name)
        .with_hint(
            "Draw it in that font first, or run `glyph extract-strokes` on it there if it has only an outline.",
        ));
    }
    let new_name = as_name.unwrap_or(name);
    crate::model::validate_glyph_name(new_name)?;

    let mut copier = Copier {
        target,
        source,
        label: source_label,
        brought: Vec::new(),
        placed_here: Vec::new(),
        on_the_way: Vec::new(),
    };
    let mut glyph = copier.copy_one(from, new_name)?;
    let replaced = match target.glyphs.get(new_name) {
        Some(old) => {
            glyph.unicodes = old.unicodes.clone();
            true
        }
        None => false,
    };

    // Draw the outlines here, parts first. Each one is drawn in a font that
    // already holds the parts that it places.
    let mut ops = Vec::with_capacity(copier.brought.len() + 1);
    let mut scratch: Option<Font> = None;
    for mut part in std::mem::take(&mut copier.brought) {
        let font = scratch.get_or_insert_with(|| target.clone());
        part.outline = crate::expand::expand_in(font, &part, &Default::default())?;
        font.insert_glyph(part.clone());
        ops.push(Op::RestoreGlyph { glyph: part });
    }
    glyph.outline = crate::expand::expand_in(
        scratch.as_ref().unwrap_or(target),
        &glyph,
        &Default::default(),
    )?;
    let brought_along: Vec<String> = ops
        .iter()
        .filter_map(|op| match op {
            Op::RestoreGlyph { glyph } => Some(glyph.name.clone()),
            _ => None,
        })
        .collect();
    ops.push(Op::RestoreGlyph { glyph });
    let op = if ops.len() == 1 {
        ops.remove(0)
    } else {
        Op::Batch {
            label: Some(format!("copy glyph {new_name} with its parts")),
            ops,
        }
    };
    Ok(Copied {
        glyph: new_name.to_owned(),
        replaced,
        scale: scale_of(source, from, target),
        brought_along,
        placed_from_this_font: copier.placed_here,
        op,
    })
}

/// How much larger a glyph of `source` becomes in `target`, at its main zone.
fn scale_of(source: &Font, glyph: &Glyph, target: &Font) -> f64 {
    let (s, t) = (&source.metrics, &target.metrics);
    match Case::of(source, glyph) {
        Case::Lower => t.x_height / s.x_height,
        Case::Upper => t.cap_height / s.cap_height,
    }
}

/// Whether the glyph has a cell of its own in a monospace font. Every glyph
/// has one except a mark, which is drawn around its origin and placed by it.
fn celled(glyph: &Glyph) -> bool {
    !glyph.name.starts_with(MARK_PREFIX) && !glyph.is_mark()
}

struct Copier<'a> {
    target: &'a Font,
    source: &'a Font,
    label: &'a str,
    /// Parts copied with the glyph, each before the glyphs that place it.
    brought: Vec<Glyph>,
    /// Parts that this font already had, in the order they were found.
    placed_here: Vec<String>,
    /// The glyphs being copied, outermost first, so that a cycle is caught.
    on_the_way: Vec<String>,
}

impl Copier<'_> {
    /// Copy `from` of the source as `new_name` here. Every part that it
    /// places is either found here or copied with it. The outline is left
    /// empty, and is drawn once every part is in place.
    fn copy_one(&mut self, from: &Glyph, new_name: &str) -> Result<Glyph> {
        // Every field is named. So when someone adds a field to `Glyph`,
        // this stops compiling until they decide how a copy treats it.
        let Glyph {
            // The name that the copy takes here.
            name: _,
            unicodes,
            advance,
            // Drawn with this font's pen. The shape is borrowed and the
            // weight is this font's, so the status is derived, not designed.
            status: _,
            strokes,
            pen: _,
            pen_scale: _,
            // The copy is drawn with this font's whole pen, so a most that
            // was set for the other font's pen does not apply.
            pen_scale_at_most: _,
            // How its apexes are drawn is part of the letter's look, so the
            // copy keeps it.
            apex,
            // Drawn again here, from what the copy holds.
            outline: _,
            // Anchored to the strokes and measured in pen widths, so they
            // move the same points in this font's drawing.
            overrides,
            baked,
            anchors,
            ligature_of,
            ligature_kind,
            run_piece,
            terminal_symbol,
            composed,
            shaping,
            reordering,
            alternate,
            components,
            shapes,
            layers,
            // Tracing pictures for drawing the glyph in the other font, at
            // that font's size and on its disk. They are not part of the glyph.
            background: _,
            foreground: _,
            joins,
            // A form that a person edited in the other font is only a copy
            // here. The join engine may draw it again from this font's letter.
            join_form_by_hand: _,
            joins_drawn_from: _,
            // A ligature edited by hand in the other font matches that
            // font's letters, not the letters of this one.
            ligature_by_hand: _,
            structure,
            // The copy places the parts where the other font's layout put
            // them, so it was laid out by the same rule.
            layout_engine,
            position_form,
        } = from;
        if *baked && strokes.is_empty() && shapes.is_empty() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "glyph `{}` in {} has only an outline, no strokes to borrow",
                    from.name, self.label
                ),
            )
            .with_detail("glyph", from.name.as_str())
            .with_hint(
                "Run `glyph extract-strokes` on it in that font first, so it has a skeleton to lend.",
            ));
        }
        self.on_the_way.push(from.name.clone());

        let (s, t) = (&self.source.metrics, &self.target.metrics);
        let sx = scale_of(self.source, from, self.target);
        // Map each part onto its own lines (the а of a Га ligature onto the
        // x-height). The zones are read in the source's units, before the
        // width is scaled.
        let zones = GlyphZones::of(self.source, from, s, t);
        let map = |p: Point| Point::new(p.x * sx, zones.map(p).y);
        let map_svg = |path: &SvgPath| -> Result<SvgPath> {
            Ok(SvgPath::from_bezpath(&map_path(&path.to_bezpath()?, map)))
        };

        let mut placed = Vec::with_capacity(components.len());
        for c in components {
            placed.push(self.place(c, new_name, &map)?);
        }
        let mut glyph = Glyph {
            name: new_name.to_owned(),
            unicodes: unicodes
                .iter()
                .copied()
                .filter(|c| {
                    !self
                        .target
                        .glyphs
                        .values()
                        .any(|g| g.name != new_name && g.unicodes.contains(c))
                })
                .collect(),
            advance: advance * sx,
            status: GlyphStatus::Derived,
            apex: *apex,
            strokes: strokes
                .iter()
                .map(|stroke| {
                    let mut stroke = stroke.clone();
                    stroke.skeleton = map_svg(&stroke.skeleton)?;
                    Ok(stroke)
                })
                .collect::<Result<_>>()?,
            pen: None,
            pen_scale: None,
            pen_scale_at_most: false,
            outline: Vec::new(),
            overrides: overrides.clone(),
            baked: false,
            anchors: anchors
                .iter()
                .map(|a| {
                    let p = map(Point::new(a.x, a.y));
                    Anchor {
                        name: a.name.clone(),
                        x: p.x,
                        y: p.y,
                    }
                })
                .collect(),
            ligature_of: ligature_of.clone(),
            ligature_kind: *ligature_kind,
            run_piece: run_piece.clone(),
            terminal_symbol: terminal_symbol.clone(),
            composed: *composed,
            shaping: *shaping,
            reordering: reordering.clone(),
            alternate: alternate.clone(),
            components: placed,
            shapes: shapes
                .iter()
                .map(|shape| map_shape(shape, map, sx))
                .collect(),
            layers: layers
                .iter()
                .map(|layer| {
                    Ok(ColorLayer {
                        outline: layer
                            .outline
                            .iter()
                            .map(|c| {
                                Ok(Contour {
                                    path: map_svg(&c.path)?,
                                })
                            })
                            .collect::<Result<_>>()?,
                        gradient: layer.gradient.map(|g| {
                            let (a, b) = (map(Point::new(g.x0, g.y0)), map(Point::new(g.x1, g.y1)));
                            Gradient {
                                x0: a.x,
                                y0: a.y,
                                x1: b.x,
                                y1: b.y,
                                ..g
                            }
                        }),
                        ..layer.clone()
                    })
                })
                .collect::<Result<_>>()?,
            background: None,
            foreground: None,
            joins: *joins,
            join_form_by_hand: None,
            joins_drawn_from: None,
            ligature_by_hand: None,
            // The parts of a composition are referred to by name, so the
            // structure still holds in this font. A position form names its
            // base here too.
            structure: structure.clone(),
            layout_engine: *layout_engine,
            position_form: position_form.clone(),
        };
        if let Some(width) = self.target.monospace
            && celled(&glyph)
        {
            glyph.recentre_in(width)?;
        }
        self.on_the_way.pop();
        Ok(glyph)
    }

    /// Where component `c` of a glyph copied as `new_name` lands in this
    /// font. It refers to this font's glyph of that name when there is one,
    /// or else to a copied one. The part keeps its own scale and turn, and
    /// its origin moves with the glyph's lines. A part may sit elsewhere in
    /// its cell here (a wider E, a monospace cell). Then it is placed centre
    /// on centre, where the other font placed its own.
    fn place(
        &mut self,
        c: &Component,
        new_name: &str,
        map: &impl Fn(Point) -> Point,
    ) -> Result<Component> {
        let base = c.base.as_str();
        if base == new_name || self.on_the_way.iter().any(|n| n == base) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("the copy of `{new_name}` would be built from itself, through `{base}`"),
            )
            .with_detail("glyph", new_name)
            .with_hint("Copy it under another name with `--as`."));
        }
        let Some(part) = self.source.glyphs.get(base) else {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "`{}` in {} is built from `{base}`, which that font does not have",
                    self.on_the_way.last().map_or(new_name, String::as_str),
                    self.label
                ),
            )
            .with_detail("part", base)
            .with_hint(format!(
                "Add `{base}` to that font, or take the part out there with `glyph remove-part`, then copy again."
            )));
        };
        let here_advance = match self.target.glyphs.get(base) {
            Some(own) => {
                if !self.placed_here.iter().any(|n| n == base) {
                    self.placed_here.push(base.to_owned());
                }
                own.advance
            }
            None => match self.brought.iter().find(|g| g.name == base) {
                Some(done) => done.advance,
                None => {
                    let copied = self.copy_one(part, base)?;
                    let advance = copied.advance;
                    self.brought.push(copied);
                    advance
                }
            },
        };
        let [a, b, cc, d, dx, dy] = c.transform;
        let origin = map(Point::new(dx, dy));
        let shift = if celled(part) {
            (here_advance - part.advance * scale_of(self.source, part, self.target)) / 2.0
        } else {
            0.0
        };
        Ok(Component {
            base: base.to_owned(),
            transform: [a, b, cc, d, origin.x - a * shift, origin.y - b * shift],
        })
    }
}

/// Move a shape onto this font's lines and size it by `scale`. Its centre
/// (or each corner of a polygon) goes through `map`. Circles, drops and
/// flames keep their exact form, so they scale evenly. A rectangle's edges
/// follow the lines that they sit on, as the blocks of a terminal must.
fn map_shape(shape: &Shape, map: impl Fn(Point) -> Point, scale: f64) -> Shape {
    let centre = |cx: f64, cy: f64| map(Point::new(cx, cy));
    match *shape {
        Shape::Circle { cx, cy, r } => {
            let c = centre(cx, cy);
            Shape::Circle {
                cx: c.x,
                cy: c.y,
                r: r * scale,
            }
        }
        Shape::Ellipse {
            cx,
            cy,
            rx,
            ry,
            angle_deg,
        } => {
            let c = centre(cx, cy);
            Shape::Ellipse {
                cx: c.x,
                cy: c.y,
                rx: rx * scale,
                ry: ry * scale,
                angle_deg,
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
            let c = centre(cx, cy);
            Shape::Arc {
                cx: c.x,
                cy: c.y,
                r: r * scale,
                width: width * scale,
                start_deg,
                end_deg,
            }
        }
        Shape::Drop {
            cx,
            cy,
            r,
            apex,
            angle_deg,
        } => {
            let c = centre(cx, cy);
            Shape::Drop {
                cx: c.x,
                cy: c.y,
                r: r * scale,
                apex,
                angle_deg,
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
            let c = centre(cx, cy);
            Shape::Flame {
                cx: c.x,
                cy: c.y,
                r: r * scale,
                height,
                lean,
                tongue,
            }
        }
        Shape::Rectangle {
            cx,
            cy,
            width,
            height,
        } => {
            let (low, high) = (
                map(Point::new(cx, cy - height / 2.0)),
                map(Point::new(cx, cy + height / 2.0)),
            );
            Shape::Rectangle {
                cx: low.x,
                cy: (low.y + high.y) / 2.0,
                width: width * scale,
                height: high.y - low.y,
            }
        }
        Shape::Polygon { ref points } => Shape::Polygon {
            points: points
                .iter()
                .map(|&[x, y]| {
                    let p = map(Point::new(x, y));
                    [p.x, p.y]
                })
                .collect(),
        },
    }
}
