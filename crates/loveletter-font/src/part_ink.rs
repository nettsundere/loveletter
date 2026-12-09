//! How much room each part of a glyph gets: the ink box of every part that
//! the glyph places, as the glyph draws it. A composed Han character stores
//! only where each part goes (a transform). Its pen draws the part's
//! skeleton there, so the part's ink is wider than the transform alone
//! says. `glyph measure` reports this box in em and in font units, with the
//! slot that the structure gives the part (the inner part of ⿸𭤨票 is 票).
//!
//! A reference face (Hiragino, say) stores no parts. Its outline is one list
//! of contours. loveletter splits that list into the same slots, one contour
//! at a time: each contour goes to the part whose ink, laid over the
//! reference's ink, lies nearest it. Where the reference draws two parts in
//! one contour, no split can tell them apart, and the reply says so instead
//! of guessing.

use kurbo::{Affine, BezPath, Line, ParamCurveNearest, PathEl, Point, Rect, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::expand::ExpandOptions;
use crate::han_structure::{Node, Structure, lay_out};
use crate::model::{Contour, Font, Glyph, Position, SvgPath};
use crate::parts::{PartDrawn, drawn_and_placed, part_drawn, placed_affine};
use crate::{Error, ErrorCode, Result};

/// A box of ink: its lower left corner, measured from the glyph's origin and
/// baseline, and its size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InkBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl InkBox {
    /// The box in font units, to a tenth of a unit.
    fn units(r: Rect) -> InkBox {
        let tenth = |v: f64| (v * 10.0).round() / 10.0 + 0.0;
        InkBox {
            x: tenth(r.x0),
            y: tenth(r.y0),
            width: tenth(r.width()),
            height: tenth(r.height()),
        }
    }

    /// The box in em: font units divided by the units per em, to a
    /// thousandth.
    fn em(r: Rect, upm: f64) -> InkBox {
        let em = |v: f64| (v / upm * 1000.0).round() / 1000.0 + 0.0;
        InkBox {
            x: em(r.x0),
            y: em(r.y0),
            width: em(r.width()),
            height: em(r.height()),
        }
    }
}

/// One part of a glyph and the room it gets, as `glyph measure` reports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PartInk {
    /// Its place among the glyph's components, from 0, as `glyph show`
    /// numbers its `parts`.
    pub component: usize,
    /// The glyph placed.
    pub glyph: String,
    /// The character of the structure that the part stands for (票 in
    /// ⿸𭤨票). Left out for a part that a person placed by hand.
    #[serde(rename = "char", default, skip_serializing_if = "Option::is_none")]
    pub ch: Option<char>,
    /// The slot that the structure gives the part: left, right, top,
    /// bottom, middle, outer or inner. Null for a part that a person placed
    /// by hand.
    pub slot: Option<Position>,
    /// The part's ink as the glyph draws it, in em (fractions of the units
    /// per em): the lower left corner from the glyph's origin and baseline,
    /// then the width and the height. Null for a part that draws nothing.
    pub ink: Option<InkBox>,
    /// The same box in font units.
    pub ink_units: Option<InkBox>,
    /// The same part in the reference face that `--against` names: its ink,
    /// split out of the reference's outline by contour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub against: Option<AgainstInk>,
}

/// One part's ink in a reference face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgainstInk {
    /// The ink of the contours that fell to this part, in em, measured as
    /// [`PartInk::ink`] is. Null when the outline cannot be split here
    /// (`why` says why).
    pub ink: Option<InkBox>,
    /// The same box in the reference's own units.
    pub ink_units: Option<InkBox>,
    /// How many of the reference's contours fell to this part.
    pub contours: usize,
    /// Why there is no box: the reference draws this part and another in
    /// one contour, or none of its contours lies nearest this part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// A reference face's drawing of one character, to split by the parts of
/// our glyph.
#[derive(Debug, Clone)]
pub struct ReferenceDrawing<'a> {
    /// The face's name, for the messages: `Hiragino Sans GB W3`.
    pub face: &'a str,
    /// The face's units per em.
    pub upm: f64,
    /// The outline of the character, one path per contour.
    pub contours: Vec<BezPath>,
}

/// Every part of `glyph` and the room it gets, in component order. With a
/// reference, each part also carries its ink in the reference.
pub fn part_inks(
    font: &Font,
    glyph: &Glyph,
    reference: Option<&ReferenceDrawing<'_>>,
) -> Result<Vec<PartInk>> {
    let upm = f64::from(font.metrics.upm.max(1));
    let slots = slots(font, glyph);
    let mut paths = Vec::with_capacity(glyph.components.len());
    let mut parts = Vec::with_capacity(glyph.components.len());
    for (i, component) in glyph.components.iter().enumerate() {
        let path = path_of(&part_contours(font, glyph, i)?)?;
        let ink = (!path.elements().is_empty()).then(|| path.bounding_box());
        let (ch, slot) = slots[i].map_or((None, None), |(c, p)| (Some(c), Some(p)));
        parts.push(PartInk {
            component: i,
            glyph: component.base.clone(),
            ch,
            slot,
            ink: ink.map(|r| InkBox::em(r, upm)),
            ink_units: ink.map(InkBox::units),
            against: None,
        });
        paths.push(ink.map(|_| path));
    }
    if let Some(reference) = reference {
        let names: Vec<String> = parts
            .iter()
            .map(|p| p.ch.map_or_else(|| format!("`{}`", p.glyph), String::from))
            .collect();
        for (part, split) in parts
            .iter_mut()
            .zip(split_reference(&paths, reference, &names))
        {
            part.against = Some(split);
        }
    }
    Ok(parts)
}

/// [`part_inks`] for each of `glyphs`, without a reference, measured in
/// parallel. A glyph that places no part gets an empty list.
pub fn part_inks_each(font: &Font, glyphs: &[&Glyph]) -> Result<Vec<Vec<PartInk>>> {
    use rayon::prelude::*;
    glyphs
        .par_iter()
        .map(|g| {
            if g.components.is_empty() {
                Ok(Vec::new())
            } else {
                part_inks(font, g, None)
            }
        })
        .collect()
}

/// The whole ink of a reference drawing: in em and in its own units. `None`
/// for a drawing with no ink.
pub fn reference_ink(reference: &ReferenceDrawing<'_>) -> Option<(InkBox, InkBox)> {
    let whole = union(reference.contours.iter().map(Shape::bounding_box))?;
    Some((InkBox::em(whole, reference.upm), InkBox::units(whole)))
}

/// The outline that the part `index` of `host` draws there, in the host's
/// units: its skeleton drawn with the host's pen where the host draws it so,
/// else its own outline placed (see [`crate::parts::part_drawn`]).
pub fn part_contours(font: &Font, host: &Glyph, index: usize) -> Result<Vec<Contour>> {
    let Some(component) = host.components.get(index) else {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("`{}` has no part {index}", host.name),
        )
        .with_hint(format!(
            "`glyph show {}` lists its parts, numbered from 0.",
            host.name
        )));
    };
    let opts = ExpandOptions::default();
    if part_drawn(font, host, component).0 == PartDrawn::Skeleton {
        // The host with this part alone, drawn as the host draws its parts:
        // the skeleton placed, then the host's pen. A pen that the host
        // derives from its white is the whole host's, so it is taken from
        // the whole host and kept.
        let alone = Glyph {
            strokes: Vec::new(),
            shapes: Vec::new(),
            outline: Vec::new(),
            components: vec![component.clone()],
            ..host.clone()
        };
        if let (Some(mut drawn), _) = drawn_and_placed(font, &alone) {
            if host.pen_scale.is_none() {
                drawn.pen_scale = Some(drawn_pen_scale(font, host)?);
            }
            return crate::expand::expand_in(font, &drawn, &opts);
        }
    }
    let base = font.glyph(&component.base)?;
    let outline = if base.baked {
        base.outline.clone()
    } else {
        crate::expand::expand_with_style(font, base, font.style_of(host), &opts)?
    };
    let affine = placed_affine(font, host, component);
    outline
        .iter()
        .map(|c| {
            Ok(Contour {
                path: SvgPath::from_bezpath(&(affine * c.path.to_bezpath()?)),
            })
        })
        .collect()
}

/// The fraction of its style's pen that `glyph` draws its strokes and the
/// skeletons of its parts at. A Han character composed from parts derives
/// it from the white of all of them together, so it is read from the
/// glyph with its parts copied in, as the expander draws it.
pub fn drawn_pen_scale(font: &Font, glyph: &Glyph) -> Result<f64> {
    if let Some(scale) = glyph.pen_scale {
        return Ok(scale);
    }
    let (drawn, _) = drawn_and_placed(font, glyph);
    font.drawn_pen_scale(drawn.as_ref().unwrap_or(glyph))
}

fn path_of(contours: &[Contour]) -> Result<BezPath> {
    let mut all = BezPath::new();
    for c in contours {
        all.extend(c.path.to_bezpath()?);
    }
    Ok(all)
}

fn union(mut boxes: impl Iterator<Item = Rect>) -> Option<Rect> {
    let first = boxes.next()?;
    Some(boxes.fold(first, |a, b| a.union(b)))
}

/// The character and slot of each component of a composed glyph, in
/// component order; `None` for each when the glyph was not composed from a
/// structure. Each leaf of the structure is one component, unless the
/// composer placed a part as the pieces it is drawn from. The layout is
/// then read again to learn which piece is which.
pub(crate) fn slots(font: &Font, glyph: &Glyph) -> Vec<Option<(char, Position)>> {
    let none = vec![None; glyph.components.len()];
    let Some(text) = glyph.structure.as_deref() else {
        return none;
    };
    if crate::hangul::parse_structure(text).is_some() {
        return none;
    }
    let Ok(parsed) = Structure::parse(text) else {
        return none;
    };
    let mut leaves = Vec::new();
    leaves_with_slots(&parsed.root, Position::Outer, &mut leaves);
    if leaves.len() == glyph.components.len() {
        return leaves.into_iter().map(Some).collect();
    }
    let pen = font.pen_of(glyph).width;
    match lay_out(font, Some(glyph), pen, &parsed) {
        Ok(layout) if layout.parts.len() == glyph.components.len() => layout
            .parts
            .iter()
            .map(|p| Some((p.ch, p.position)))
            .collect(),
        _ => none,
    }
}

fn leaves_with_slots(node: &Node, position: Position, out: &mut Vec<(char, Position)>) {
    match node {
        Node::Part(c) => out.push((*c, position)),
        Node::Composite { operator, parts } => {
            for (part, slot) in parts.iter().zip(operator.positions()) {
                leaves_with_slots(part, *slot, out);
            }
        }
    }
}

/// How much of a contour must lie nearest a second part before the contour
/// counts as drawing both. A contour that follows one part lies mostly
/// nearest it, even where the reference sets that part wider than our glyph
/// does. Measured on Hiragino Sans GB against the 23 ⿸𭤨 characters of Sea of
/// Love (2026-11-07): a contour of one part lay at most 28% nearest another,
/// and the four contours that drew two parts lay 34% to 42% nearest the
/// lesser one.
const SHARED_CONTOUR: f64 = 0.3;

/// Split the reference's contours between the parts whose ink `guide`
/// holds (in our units; `None` for a part that draws nothing). Our ink is
/// first laid over the reference's ink, box on box, so that a face drawn
/// larger or set lower still lines up. Each contour then goes to the part
/// that most of its length lies nearest. A contour that lies near two parts
/// in large shares draws both, and neither part gets a box. `names` names
/// the parts for the messages.
fn split_reference(
    guide: &[Option<BezPath>],
    reference: &ReferenceDrawing<'_>,
    names: &[String],
) -> Vec<AgainstInk> {
    let empty = |why: String| AgainstInk {
        ink: None,
        ink_units: None,
        contours: 0,
        why: Some(why),
    };
    let ours = union(guide.iter().flatten().map(Shape::bounding_box));
    let theirs = union(reference.contours.iter().map(Shape::bounding_box));
    let (Some(ours), Some(theirs)) = (ours, theirs) else {
        let why = format!("{} draws no ink to split", reference.face);
        return guide.iter().map(|_| empty(why.clone())).collect();
    };
    let over = lay_over(ours, theirs);
    let parts: Vec<Option<Guide>> = guide
        .iter()
        .map(|p| p.as_ref().map(|p| Guide::of(over * p.clone())))
        .collect();
    let step = reference.upm / 200.0;
    let mut boxes: Vec<Option<Rect>> = vec![None; guide.len()];
    let mut counts = vec![0usize; guide.len()];
    // For a part drawn in one contour with another: that part, the part
    // that less of the contour lies nearest, and that share in per cent.
    let mut shared: Vec<Option<(usize, usize, f64)>> = vec![None; guide.len()];
    for contour in &reference.contours {
        let mut near = vec![0.0; guide.len()];
        for (point, weight) in samples(contour, step) {
            let nearest = parts
                .iter()
                .enumerate()
                .filter_map(|(i, g)| g.as_ref().map(|g| (i, g.distance(point))))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, _)) = nearest {
                near[i] += weight;
            }
        }
        let total: f64 = near.iter().sum();
        if total <= 0.0 {
            continue;
        }
        let mut ranked: Vec<usize> = (0..guide.len()).collect();
        ranked.sort_by(|a, b| near[*b].total_cmp(&near[*a]));
        let first = ranked[0];
        if let Some(&second) = ranked.get(1)
            && near[second] / total >= SHARED_CONTOUR
        {
            let share = (near[second] / total * 100.0).round();
            shared[first] = Some((second, second, share));
            shared[second] = Some((first, second, share));
        }
        let b = contour.bounding_box();
        boxes[first] = Some(boxes[first].map_or(b, |a| a.union(b)));
        counts[first] += 1;
    }
    (0..guide.len())
        .map(|i| {
            if guide[i].is_none() {
                return empty("the part draws nothing in this glyph, so nothing is split for it".into());
            }
            if let Some((other, lesser, share)) = shared[i] {
                return AgainstInk {
                    ink: None,
                    ink_units: None,
                    contours: counts[i],
                    why: Some(format!(
                        "{} draws {} and {} in one contour, and {share}% of it lies nearest {}. Its outline cannot be split between them",
                        reference.face, names[i], names[other], names[lesser]
                    )),
                };
            }
            match boxes[i] {
                Some(b) => AgainstInk {
                    ink: Some(InkBox::em(b, reference.upm)),
                    ink_units: Some(InkBox::units(b)),
                    contours: counts[i],
                    why: None,
                },
                None => empty(format!(
                    "none of the contours of {} lies nearest {}",
                    reference.face, names[i]
                )),
            }
        })
        .collect()
}

/// The affine that lays the box `from` over the box `onto`, each side
/// scaled on its own. A box with no width or height keeps its scale on that
/// side.
fn lay_over(from: Rect, onto: Rect) -> Affine {
    let scale = |a: f64, b: f64| if a > 1e-9 { b / a } else { 1.0 };
    let (sx, sy) = (
        scale(from.width(), onto.width()),
        scale(from.height(), onto.height()),
    );
    Affine::translate((onto.x0, onto.y0))
        * Affine::scale_non_uniform(sx, sy)
        * Affine::translate((-from.x0, -from.y0))
}

/// One part's ink, ready to measure distances to: the path, for whether a
/// point is inside it, and its edges as straight lines.
struct Guide {
    path: BezPath,
    edges: Vec<Line>,
}

impl Guide {
    fn of(path: BezPath) -> Guide {
        let mut edges = Vec::new();
        let mut start = Point::ZERO;
        let mut last = Point::ZERO;
        kurbo::flatten(path.elements().iter().copied(), 1.0, |el| match el {
            PathEl::MoveTo(p) => {
                start = p;
                last = p;
            }
            PathEl::LineTo(p) => {
                edges.push(Line::new(last, p));
                last = p;
            }
            PathEl::ClosePath => {
                edges.push(Line::new(last, start));
                last = start;
            }
            _ => {}
        });
        Guide { path, edges }
    }

    /// How far `p` lies from the ink: 0 inside it.
    fn distance(&self, p: Point) -> f64 {
        if self.path.winding(p) != 0 {
            return 0.0;
        }
        self.edges
            .iter()
            .map(|e| e.nearest(p, 1e-6).distance_sq)
            .fold(f64::INFINITY, f64::min)
            .sqrt()
    }
}

/// Points along a contour about `step` apart, each with the length of
/// outline that it stands for.
fn samples(contour: &BezPath, step: f64) -> Vec<(Point, f64)> {
    let mut out = Vec::new();
    let mut start = Point::ZERO;
    let mut last = Point::ZERO;
    let along = |a: Point, b: Point, out: &mut Vec<(Point, f64)>| {
        let length = (b - a).hypot();
        if length <= 0.0 {
            return;
        }
        let n = (length / step).ceil().max(1.0);
        for k in 0..n as usize {
            let t = (k as f64 + 0.5) / n;
            out.push((a.lerp(b, t), length / n));
        }
    };
    kurbo::flatten(contour.elements().iter().copied(), 0.5, |el| match el {
        PathEl::MoveTo(p) => {
            start = p;
            last = p;
        }
        PathEl::LineTo(p) => {
            along(last, p, &mut out);
            last = p;
        }
        PathEl::ClosePath => {
            along(last, start, &mut out);
            last = start;
        }
        _ => {}
    });
    out
}

// Why not the CLI or the UI: the CLI tests split reference outlines from loveletter's own
// fonts, whose parts never share a contour by accident; two shapes that run into each other
// are drawn here by hand.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, size: f64) -> BezPath {
        Rect::new(x, y, x + size, y + size).to_path(0.1)
    }

    #[test]
    fn a_contour_that_runs_through_two_parts_splits_neither() {
        let guide = vec![
            Some(square(0.0, 0.0, 400.0)),
            Some(square(600.0, 0.0, 400.0)),
        ];
        let names = vec!["a".to_owned(), "b".to_owned()];
        // The reference draws the two squares a little wider apart, and
        // each on its own: each goes to its part.
        let apart = ReferenceDrawing {
            face: "Apart",
            upm: 1000.0,
            contours: vec![square(0.0, 0.0, 450.0), square(650.0, 0.0, 450.0)],
        };
        let split = split_reference(&guide, &apart, &names);
        assert_eq!(split[0].ink_units.unwrap().width, 450.0);
        assert_eq!(split[1].ink_units.unwrap().x, 650.0);
        // One bar across both: neither part gets a box, and both say why.
        let joined = ReferenceDrawing {
            face: "Joined",
            upm: 1000.0,
            contours: vec![Rect::new(0.0, 0.0, 1000.0, 400.0).to_path(0.1)],
        };
        let split = split_reference(&guide, &joined, &names);
        assert!(split.iter().all(|s| s.ink.is_none()), "{split:?}");
        assert!(
            split[0].why.as_deref().unwrap().contains("a and b"),
            "{split:?}"
        );
    }
}
