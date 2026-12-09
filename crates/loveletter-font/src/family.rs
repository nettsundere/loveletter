//! A family of styles, where each style is a complete font of its own (a
//! designspace source: Regular, Bold, Italic…), and how one edit reaches all
//! of them.
//!
//! The family shares its structure and keeps each style's look apart. The
//! skeleton, anchors, code points, ligature and shaping of a glyph belong to
//! the family. An edit to them in one style is carried to every other style
//! whose copy of the glyph still follows it. The pen of the style, a glyph's
//! fraction of that pen, the advance, sidebearings, kerning, metrics and baked
//! outlines belong to each style. An edit to them stays in the style that it
//! was made in.
//!
//! A pen that a person gives one glyph is the family's choice, in the weight
//! of each style. It travels to every style whose copy of the glyph follows
//! the pen of the edited style. It is scaled by how much heavier that style
//! draws the glyph (see [`pen_in_style`]). A style that gave the glyph a pen
//! of its own keeps it.
//!
//! A style's glyph follows the family while its drawing is the same as the
//! drawing of the edited style before the edit: skeleton, shapes and placed
//! marks. A style that drew the glyph its own way (other strokes, its own
//! shapes or mark placements, or a baked outline) keeps its drawing, and the
//! reply of the carry reports that. This is the override for one style.
//! Nothing marks it except the drawing itself, so it cannot go stale. A mark
//! is a glyph like any other, so a style that gives a mark its own size keeps
//! that size when the family's size changes.
//!
//! The skeleton alone travels further than the whole drawing. A style that
//! scaled a mark, drew a shape of its own or spaced the glyph its own way
//! still shares the skeleton while its strokes match the family's (see
//! [`skeleton_offset`]). A skeleton or anchor edit reaches such a glyph. Only
//! the strokes or anchors are replaced, so the style keeps its own drawing
//! beside them. An edit to shapes, placed marks, the pen or spacing stays in
//! the style that it was made in.
//!
//! A character composed from its structure is laid out in each style for the
//! style's own pen, so its parts sit differently in each style. It still
//! follows the family while each style composes it from the same structure
//! and the same parts. A hand edit forgets the structure. After that, nothing
//! would show that the style's parts were the family's. So when new strokes
//! reach such a character, the style also takes the parts as the edited style
//! places them. When the edited style drops all its parts, before the new
//! strokes or after them, every style that follows drops them in the same
//! change. A style that places the parts its own way keeps its drawing whole,
//! and the reply names it.
//!
//! Joining is split by level in the same way. Whether the letters join, and
//! whether one letter joins, are decisions of the family, and they travel.
//! The joined forms are drawn from the letters of each style, so they belong
//! to each style and never travel as glyphs. A style that the decision
//! reaches draws its forms again from its own letters.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Component, Font, Glyph, Pen};
use crate::ops::{Op, apply};
use crate::{Error, ErrorCode, Result};

/// A style that kept its own drawing of a glyph when an edit was carried to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Kept {
    pub glyph: String,
    pub reason: KeptReason,
}

/// Why a style kept its own drawing of a glyph when an edit was carried to
/// it. Each reason is written as the words that the reply shows. The reason
/// also decides what the person runs next: a style that places the parts its
/// own way wants the family's drawing back, and a style with a pen of its
/// own wants that pen cleared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum KeptReason {
    #[serde(rename = "this style has no such glyph")]
    NoSuchGlyph,
    #[serde(rename = "this style lacks what the glyph is built from")]
    LacksItsParts,
    #[serde(rename = "this style could not place the edit")]
    EditNotPlaced,
    #[serde(rename = "this style has a baked outline of its own")]
    BakedOutline,
    #[serde(rename = "this style draws the glyph its own way")]
    OwnDrawing,
    #[serde(rename = "this style places the parts its own way")]
    PartsPlacedOwnWay,
    #[serde(rename = "this style draws the glyph with parts of its own")]
    DrawnWithOwnParts,
    #[serde(rename = "this style gives the mark its own shape")]
    OwnMarkShape,
    #[serde(rename = "this style places its anchors its own way")]
    OwnAnchors,
    #[serde(rename = "this style overrides the outline its own way")]
    OwnOverrides,
    #[serde(rename = "the new skeleton would move this style's drawing past the tolerance")]
    LookWouldMove,
    #[serde(rename = "this style gives the glyph a pen of its own")]
    OwnPen,
    #[serde(rename = "this style draws the glyph with the style's pen")]
    StylePen,
    #[serde(rename = "this style could not join the letter")]
    JoinFailed,
    #[serde(rename = "this style could not draw the glyph")]
    DrawingFailed,
}

impl KeptReason {
    /// Every reason, in the order of the declaration.
    pub const ALL: [KeptReason; 15] = [
        KeptReason::NoSuchGlyph,
        KeptReason::LacksItsParts,
        KeptReason::EditNotPlaced,
        KeptReason::BakedOutline,
        KeptReason::OwnDrawing,
        KeptReason::PartsPlacedOwnWay,
        KeptReason::DrawnWithOwnParts,
        KeptReason::OwnMarkShape,
        KeptReason::OwnAnchors,
        KeptReason::OwnOverrides,
        KeptReason::LookWouldMove,
        KeptReason::OwnPen,
        KeptReason::StylePen,
        KeptReason::JoinFailed,
        KeptReason::DrawingFailed,
    ];

    /// The words that the reply shows, the same as its JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            KeptReason::NoSuchGlyph => "this style has no such glyph",
            KeptReason::LacksItsParts => "this style lacks what the glyph is built from",
            KeptReason::EditNotPlaced => "this style could not place the edit",
            KeptReason::BakedOutline => "this style has a baked outline of its own",
            KeptReason::OwnDrawing => "this style draws the glyph its own way",
            KeptReason::PartsPlacedOwnWay => "this style places the parts its own way",
            KeptReason::DrawnWithOwnParts => "this style draws the glyph with parts of its own",
            KeptReason::OwnMarkShape => "this style gives the mark its own shape",
            KeptReason::OwnAnchors => "this style places its anchors its own way",
            KeptReason::OwnOverrides => "this style overrides the outline its own way",
            KeptReason::LookWouldMove => {
                "the new skeleton would move this style's drawing past the tolerance"
            }
            KeptReason::OwnPen => "this style gives the glyph a pen of its own",
            KeptReason::StylePen => "this style draws the glyph with the style's pen",
            KeptReason::JoinFailed => "this style could not join the letter",
            KeptReason::DrawingFailed => "this style could not draw the glyph",
        }
    }
}

impl std::fmt::Display for KeptReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The place of a style in its family, with everything needed to take the
/// style out and put it back ([`Op::AddStyle`], [`Op::RemoveStyle`],
/// [`Op::RestoreStyle`]). This is its designspace source and its position
/// among the sources, the axes that come and go with it, and where its files
/// are kept while it is out. Designspace entries are kept as the designspace
/// writes them. The store that carries out the change reads them (see
/// [`crate::FontStore::change_family`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StyleInFamily {
    /// The name of the style: `Mono`.
    pub style: String,
    /// Its position among the sources of the family; 0 is the first style.
    pub index: usize,
    /// Its designspace source.
    pub source: serde_json::Value,
    /// The axes on which only this style places a source away from the
    /// default. They leave the family with the style and come back with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub axes: Vec<StyleAxis>,
    /// The other axes whose range is wider while the style is in the family.
    /// An added style widens the axes that it lies beyond.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<AxisRange>,
    /// The files of the style in the family, relative to the folder of the
    /// designspace: its own folder (`styles/Mono`), or its UFO when it has no
    /// folder.
    pub files: String,
    /// Where those files are kept while the style is out of the family,
    /// relative to the folder of the designspace: in the history folder of the
    /// family (`.loveletter/removed-styles/Mono`).
    pub kept_at: String,
}

/// An axis that comes and goes with a style, its position among the axes, and
/// the other sources that name it at its default (these entries are removed
/// with it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StyleAxis {
    pub index: usize,
    pub axis: serde_json::Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named_by: Vec<NamedDimension>,
}

/// The place of another style on an axis that leaves with a style: the style,
/// the position among its dimensions, and the dimension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NamedDimension {
    pub style: String,
    pub index: usize,
    pub dimension: serde_json::Value,
}

/// The range of an axis with the style in the family and without it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AxisRange {
    pub axis: String,
    pub with: (Option<f64>, Option<f64>),
    pub without: (Option<f64>, Option<f64>),
}

/// What one edit becomes in another style of the family.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Carried {
    /// The op to apply to that style, or `None` when nothing reaches it.
    pub op: Option<Op>,
    /// Glyphs that the style kept as they were, and why.
    pub kept: Vec<Kept>,
}

/// Whether `glyph` in a style follows the family drawing `family`: the same
/// skeleton, shapes and placed marks, and not a baked outline of its own. The
/// position of the drawing does not count. A style that is spaced its own way
/// slides the same drawing sideways and still follows (see
/// [`family_offset`]). The pen belongs to the style, so it is not compared.
pub fn follows_family(font: &Font, family: &Glyph, glyph: &Glyph) -> bool {
    family_offset(font, family, glyph).is_some()
}

/// How far sideways `glyph` in a style sits from the family drawing `family`
/// when it draws the same thing. Returns `Some(0.0)` when it is in place, and
/// `Some(dx)` when the style spaced it its own way (spacing slides the drawing
/// and does not change it). Returns `None` when the style draws the glyph its
/// own way. Every stroke, shape and placed component must sit the same `dx`
/// away, point for point, with the same ids, roles, ends and widths, so that a
/// redrawn glyph never passes for a respaced one. `font` is the style that
/// holds `glyph`.
pub fn family_offset(font: &Font, family: &Glyph, glyph: &Glyph) -> Option<f64> {
    if glyph.baked || family.baked {
        return None;
    }
    if glyph.strokes == family.strokes
        && glyph.shapes == family.shapes
        && same_components(font, &family.components, glyph, 0.0)
    {
        return Some(0.0);
    }
    if glyph.strokes.len() != family.strokes.len()
        || glyph.shapes.len() != family.shapes.len()
        || glyph.components.len() != family.components.len()
    {
        return None;
    }
    let dx = drawing_offset(font, family, glyph)?;
    let strokes = strokes_at(family, glyph, dx);
    let shapes = family.shapes.iter().zip(&glyph.shapes).all(|(a, b)| {
        let (ax, ay) = a.centre();
        let (bx, by) = b.centre();
        let mut moved = a.clone();
        moved.shift_x(bx - ax);
        near(bx - ax, dx) && near(by, ay) && same_shape_numbers(&moved, b)
    });
    (strokes && shapes && same_components(font, &family.components, glyph, dx)).then_some(dx)
}

/// Whether the two skeletons draw the same strokes, with the second `dx` to
/// the right: the same ids, roles, ends, widths and skeleton paths.
fn strokes_at(family: &Glyph, glyph: &Glyph, dx: f64) -> bool {
    family.strokes.iter().zip(&glyph.strokes).all(|(a, b)| {
        a.id == b.id
            && a.role == b.role
            && a.start == b.start
            && a.end == b.end
            && a.width == b.width
            && same_path_moved(&a.skeleton, &b.skeleton, dx)
    })
}

/// How far sideways the *skeleton* of `glyph` in a style sits from the
/// skeleton of the family's `family`, when it draws the same strokes (ids,
/// roles, ends, widths and paths). Returns `Some(0.0)` when it is in place,
/// and `Some(dx)` when the style spaced the glyph its own way (spacing slides
/// the skeleton and does not change it). Unlike [`family_offset`], this does
/// not compare the shapes and placed marks. A style that scaled a mark, drew a
/// shape of its own or respaced the glyph still shares the skeleton, so a
/// skeleton or anchor edit reaches it. Returns `None` when the strokes
/// themselves differ, or when either side is a baked outline (there is no
/// skeleton to share).
pub fn skeleton_offset(family: &Glyph, glyph: &Glyph) -> Option<f64> {
    if glyph.baked || family.baked {
        return None;
    }
    if family.strokes.len() != glyph.strokes.len() {
        return None;
    }
    if family.strokes == glyph.strokes {
        return Some(0.0);
    }
    let dx = stroke_dx(family, glyph)?;
    strokes_at(family, glyph, dx).then_some(dx)
}

/// Whether a style composes `glyph` the way that the family composes
/// `family`: from the same structure, with the same parts in the same order.
/// The composer lays the parts out for the pen of each style, so they may sit
/// elsewhere. Nobody placed them by hand, because a hand edit forgets the
/// structure.
fn composed_alike(family: &Glyph, glyph: &Glyph) -> bool {
    !glyph.baked
        && !family.baked
        && glyph.structure.is_some()
        && glyph.structure == family.structure
        && glyph.components.len() == family.components.len()
        && family
            .components
            .iter()
            .zip(&glyph.components)
            .all(|(a, b)| a.base == b.base)
}

/// Positions closer than this are the same position. A skeleton that spacing
/// slid is written out again, and its numbers may round.
const SAME_PLACE: f64 = 1e-3;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < SAME_PLACE
}

/// A shape moved onto the centre of another shape draws the same thing when
/// every number except the centre is equal.
fn same_shape_numbers(a: &crate::model::Shape, b: &crate::model::Shape) -> bool {
    let (mut a, mut b) = (a.clone(), b.clone());
    let (ax, _) = a.centre();
    let (bx, _) = b.centre();
    a.shift_x(-ax);
    b.shift_x(-bx);
    a.kind() == b.kind() && {
        let (_, ay) = a.centre();
        let (_, by) = b.centre();
        near(ay, by) && a.params() == b.params()
    }
}

/// The sideways distance between the first points of two skeletons: the x of
/// the first `MoveTo` of each. Returns `None` when a skeleton has no first
/// point to read.
fn stroke_dx(family: &Glyph, glyph: &Glyph) -> Option<f64> {
    let first = |p: &crate::model::SvgPath| {
        let path = p.to_bezpath().ok()?;
        path.elements().first().and_then(|el| match el {
            kurbo::PathEl::MoveTo(p) => Some(p.x),
            _ => None,
        })
    };
    Some(first(&glyph.strokes.first()?.skeleton)? - first(&family.strokes.first()?.skeleton)?)
}

/// The sideways distance between the drawing of the style and the drawing of
/// the family, read off the first thing that both draw: the first point of a
/// stroke, the centre of a shape, or a placed component. Returns `None` when
/// that cannot be read.
fn drawing_offset(font: &Font, family: &Glyph, glyph: &Glyph) -> Option<f64> {
    if !family.strokes.is_empty() && !glyph.strokes.is_empty() {
        return stroke_dx(family, glyph);
    }
    if let (Some(a), Some(b)) = (family.shapes.first(), glyph.shapes.first()) {
        return Some(b.centre().0 - a.centre().0);
    }
    family
        .components
        .iter()
        .zip(&glyph.components)
        .find(|(_, b)| !is_seated(font, glyph, b))
        .map(|(a, b)| b.transform[4] - a.transform[4])
        .or(Some(0.0))
}

/// Two skeletons that draw the same path, with the second `dx` to the right.
fn same_path_moved(a: &crate::model::SvgPath, b: &crate::model::SvgPath, dx: f64) -> bool {
    use kurbo::PathEl::{ClosePath, CurveTo, LineTo, MoveTo, QuadTo};
    let (Ok(a), Ok(b)) = (a.to_bezpath(), b.to_bezpath()) else {
        return false;
    };
    let at = |p: kurbo::Point, q: kurbo::Point| near(q.x - p.x, dx) && near(q.y, p.y);
    a.elements().len() == b.elements().len()
        && a.elements()
            .iter()
            .zip(b.elements())
            .all(|(x, y)| match (*x, *y) {
                (MoveTo(p), MoveTo(q)) | (LineTo(p), LineTo(q)) => at(p, q),
                (QuadTo(p1, p2), QuadTo(q1, q2)) => at(p1, q1) && at(p2, q2),
                (CurveTo(p1, p2, p3), CurveTo(q1, q2, q3)) => {
                    at(p1, q1) && at(p2, q2) && at(p3, q3)
                }
                (ClosePath, ClosePath) => true,
                _ => false,
            })
}

/// A mark is seated on its base by the ink of each style, and the period of a
/// middle dot on the middle of the x-height (see `mark_seating`). So where it
/// lands is decided by the style, and it is not a drawing of the style's own.
/// `glyph` holds the mark.
fn is_seated(font: &Font, glyph: &Glyph, component: &Component) -> bool {
    crate::mark_seating::is_seated(font, glyph, component)
}

/// The same components, placed the same way, with the second list `dx` to the
/// right. For a seated mark, only its base, its scale and its turn are
/// compared. `font` is the style that holds the second list.
fn same_components(font: &Font, family: &[Component], glyph: &Glyph, dx: f64) -> bool {
    let held = glyph;
    let glyph = &held.components;
    family.len() == glyph.len()
        && family.iter().zip(glyph).all(|(a, b)| {
            a.base == b.base
                && a.transform[..4] == b.transform[..4]
                && (is_seated(font, held, b)
                    || (near(b.transform[4] - a.transform[4], dx)
                        && near(b.transform[5], a.transform[5])))
        })
}

/// `op` moved `dx` to the right, for a style that spaced the glyph its own
/// way. Skeletons, shapes and placed components slide; the style seats a
/// seated mark again anyway. Returns `None` when a skeleton cannot be read.
fn moved_op(op: &Op, target: &Font, dx: f64) -> Option<Op> {
    if dx == 0.0 {
        return Some(op.clone());
    }
    let slide = kurbo::Affine::translate((dx, 0.0));
    Some(match op {
        Op::SetStrokes { glyph, strokes } => Op::SetStrokes {
            glyph: glyph.clone(),
            strokes: strokes
                .iter()
                .map(|s| {
                    let path = s.skeleton.to_bezpath().ok()?;
                    Some(crate::model::Stroke {
                        skeleton: crate::model::SvgPath::from_bezpath(&(slide * path)),
                        ..s.clone()
                    })
                })
                .collect::<Option<Vec<_>>>()?,
        },
        Op::SetShapes { glyph, shapes } => Op::SetShapes {
            glyph: glyph.clone(),
            shapes: shapes
                .iter()
                .map(|s| {
                    let mut s = s.clone();
                    s.shift_x(dx);
                    s
                })
                .collect(),
        },
        Op::SetComponents { glyph, components } => Op::SetComponents {
            glyph: glyph.clone(),
            components: components
                .iter()
                .map(|c| {
                    let mut c = c.clone();
                    let seated = target
                        .glyphs
                        .get(glyph)
                        .is_some_and(|g| is_seated(target, g, &c));
                    if !seated {
                        c.transform[4] += dx;
                    }
                    c
                })
                .collect(),
        },
        Op::SetAnchors { glyph, anchors } => Op::SetAnchors {
            glyph: glyph.clone(),
            anchors: anchors
                .iter()
                .map(|a| crate::model::Anchor {
                    x: a.x + dx,
                    ..a.clone()
                })
                .collect(),
        },
        other => other.clone(),
    })
}

/// The same anchors, with the second list `dx` to the right.
fn same_anchors(family: &[crate::model::Anchor], glyph: &[crate::model::Anchor], dx: f64) -> bool {
    family.len() == glyph.len()
        && family
            .iter()
            .zip(glyph)
            .all(|(a, b)| a.name == b.name && near(b.x - a.x, dx) && near(b.y, a.y))
}

/// Whether an op changes the structure that the family shares, and not the
/// look of one style, so that it is carried to the other styles.
pub fn is_shared(op: &Op) -> bool {
    match op {
        Op::SetStrokes { .. }
        | Op::TransformGlyph { .. }
        | Op::SetSegmentCurve { .. }
        | Op::AddGlyph { .. }
        | Op::DeleteGlyph { .. }
        | Op::SetUnicodes { .. }
        | Op::SetAnchors { .. }
        | Op::SetLigature { .. }
        | Op::SetComponents { .. }
        | Op::SetStructure { .. }
        | Op::SetPositionForm { .. }
        | Op::SetShapes { .. }
        | Op::SetShaping { .. }
        | Op::SetReordering { .. }
        | Op::SetAlternate { .. }
        | Op::SetFeatureName { .. }
        | Op::SetSamplePhrases { .. }
        | Op::SetWeightPolicy { .. }
        | Op::SetVertical { .. }
        | Op::DeriveGlyph { .. }
        | Op::SetGlyphPen { .. }
        | Op::SetGlyphJoins { .. }
        | Op::SetOverrides { .. }
        | Op::SetInfo { .. } => true,
        // An alternate, made by hand or by `font features add`, belongs to the
        // family, like the glyph that it stands in for.
        Op::RestoreGlyph { glyph } => glyph.alternate.is_some(),
        // Whether the letters join is a decision of the family.
        Op::Batch { .. } if crate::cursive::joining_run(op).is_some() => true,
        // Adding a template's script is a decision of the family.
        Op::Batch { .. } if crate::template::added_template(op).is_some() => true,
        Op::Batch { ops, .. } => ops.iter().any(is_shared),
        _ => false,
    }
}

/// What `op`, made in a style whose font was `before`, becomes in the style
/// whose font is `target`. Style ops never travel. Shared ops travel to every
/// glyph that follows the drawing of the edited style.
pub fn carry(op: &Op, before: &Font, target: &Font) -> Result<Carried> {
    // A skeleton fitted to overrides or to an outline reaches the style as
    // the family's skeleton, with the style's own overrides anchored again
    // on it (see `skeleton_fit::carried`).
    if let Some(carried) = crate::skeleton_fit::carried(op, before, target)? {
        return Ok(carried);
    }
    // Choosing a weight policy reaches the style as the choice: the style
    // removes its own pen scales, which are not the edited style's.
    if let Some(policy) = crate::weight_policy::chosen_by(op) {
        return Ok(Carried {
            op: crate::weight_policy::choose(target, policy).op,
            kept: Vec::new(),
        });
    }
    // Joining the letters reaches the style as the decision, not as the forms
    // of the edited style: the style joins its own letters.
    if let Some(run) = crate::cursive::joining_run(op) {
        let joining = match run {
            crate::cursive::JoinRun::On { tuned } => crate::cursive::join_on_tuned(target, tuned)?,
            crate::cursive::JoinRun::Off => crate::cursive::join_off(target),
        };
        return Ok(Carried {
            op: joining.op,
            kept: Vec::new(),
        });
    }
    let mut ops = Vec::new();
    let mut kept = Vec::new();
    // A template's script reaches the style with the pen that it takes in this
    // style (the style's own pen for the script's siblings), before its glyphs.
    let script_style = crate::template::added_template(op)
        .and_then(|name| crate::template::builtin(name).ok())
        .and_then(|template| crate::template::script_style_op(target, &template));
    let label = match op {
        Op::Batch { label, .. } => label.clone(),
        _ => None,
    };
    let steps: Vec<Op> = match op {
        Op::Batch { ops, .. } => ops.clone(),
        other => vec![other.clone()],
    };
    // A change of one step is compared with the two styles as they stand.
    // Nothing is applied to copies of them, so neither font is copied: two
    // copies of a 27,000-glyph family took longer than the step itself.
    if let ([step], None) = (steps.as_slice(), &script_style) {
        let relays = matches!(step, Op::SetStructure { .. });
        ops.extend(carry_step(step, before, target, &mut kept, relays));
        return Ok(Carried {
            op: packed(label, ops),
            kept,
        });
    }
    let mut before = before.clone();
    let mut target = target.clone();
    if let Some(style) = script_style {
        apply(&mut target, &style)?;
        ops.push(style);
    }
    // A letter that is set to join or to stand apart brings its forms and
    // anchors with it, drawn from the letter of the edited style. The style
    // that follows sets the letter the same way and draws its own forms (see
    // `carry_one`), so the rest of that step belongs to the edited style alone.
    let joins_set = steps.iter().any(|s| matches!(s, Op::SetGlyphJoins { .. }));
    // A delete in a change that also lays characters out again (`glyph
    // delete --recompose`) lays them out again in each style too, rather
    // than keeping them as they stood.
    let relays = steps.iter().any(|s| matches!(s, Op::SetStructure { .. }));
    // Each copy keeps one index of which glyph is drawn on which for the
    // whole change. Built again for every step, it made a change of
    // thousands of steps take minutes in each style.
    let mut before_following = crate::dependents::Following::default();
    let mut target_following = crate::dependents::Following::default();
    // A change that only lays characters out (`glyph compose --stale`) is
    // carried by comparing structures and parts, never outlines. So the
    // copies are worked on as a plan: nothing is drawn, and the characters
    // built on a laid-out part are not laid out again on the copies, which are
    // thrown away. The style lays them out for real when the change applies.
    let layouts_only = crate::ops::lays_out_only(&steps);
    if layouts_only {
        for following in [&mut before_following, &mut target_following] {
            following.deferred_han = Some(Default::default());
            following.deferred_users = Some(Default::default());
        }
    }
    // Such a change states no form and moves no code point, so the parts of
    // each copy are read once for the whole change.
    let parts = layouts_only.then(|| {
        (
            crate::han_structure::read_parts(&before),
            crate::han_structure::read_parts(&target),
        )
    });
    let apply_in =
        |font: &mut Font,
         op: &Op,
         following: &mut crate::dependents::Following,
         parts: Option<&std::sync::Arc<crate::han_structure::PartIndex>>| {
            let at: *const Font = font;
            match parts {
                Some(parts) => crate::han_structure::with_parts_read_in(parts, at, || {
                    crate::ops::apply_in(font, op, following)
                }),
                None => crate::ops::apply_in(font, op, following),
            }
        };
    let before_parts = parts.as_ref().map(|(b, _)| b);
    let target_parts = parts.as_ref().map(|(_, t)| t);
    let carry_steps = || -> Result<()> {
        for step in steps {
            if joins_set && !matches!(step, Op::SetGlyphJoins { .. }) {
                apply_in(&mut before, &step, &mut before_following, before_parts)?;
                continue;
            }
            for carried in carry_step(&step, &before, &target, &mut kept, relays) {
                apply_in(&mut target, &carried, &mut target_following, target_parts)?;
                ops.push(carried);
            }
            // The edited style moves on, so the next step is compared with it.
            apply_in(&mut before, &step, &mut before_following, before_parts)?;
        }
        Ok(())
    };
    if layouts_only {
        crate::ops::planning(carry_steps)?;
    } else {
        carry_steps()?;
    }
    Ok(Carried {
        op: packed(label, ops),
        kept,
    })
}

/// The ops that a style takes, as one op: none, the one op, or a batch under
/// the change's label.
fn packed(label: Option<String>, mut ops: Vec<Op>) -> Option<Op> {
    match ops.len() {
        0 => None,
        1 if label.is_none() => ops.pop(),
        _ => Some(Op::Batch { label, ops }),
    }
}

/// The ops that one step of a change becomes in the style `target`: what
/// [`carry_one`] makes of it, and the parts of a composed character that the
/// new strokes land on.
fn carry_step(
    op: &Op,
    before: &Font,
    target: &Font,
    kept: &mut Vec<Kept>,
    relays: bool,
) -> Vec<Op> {
    let Some(carried) = carry_one(op, before, target, kept, relays) else {
        return Vec::new();
    };
    // New strokes on a character that both styles composed alike make it a
    // hand drawing in both, and both forget the structure. The style takes
    // the parts as the edited style places them, so its copy stays the
    // family's drawing. Then the next edit to the parts, such as dropping
    // them all, reaches it too.
    if let (Op::SetStrokes { glyph, .. }, Op::SetStrokes { .. }) = (op, &carried)
        && let (Some(was), Some(there)) = (before.glyphs.get(glyph), target.glyphs.get(glyph))
        && composed_alike(was, there)
        && was.components != there.components
    {
        let parts = Op::SetComponents {
            glyph: glyph.clone(),
            components: was.components.clone(),
        };
        return vec![carried, parts];
    }
    vec![carried]
}

fn carry_one(
    op: &Op,
    before: &Font,
    target: &Font,
    kept: &mut Vec<Kept>,
    relays: bool,
) -> Option<Op> {
    let keep = |kept: &mut Vec<Kept>, glyph: &str, reason: KeptReason| {
        kept.push(Kept {
            glyph: glyph.to_owned(),
            reason,
        });
    };
    match op {
        // A skeleton edit reaches every style whose strokes still follow the
        // family, even when the style scaled a mark, drew a shape of its own or
        // respaced the glyph. Only the strokes are replaced, so the style keeps
        // its own drawing beside them.
        Op::SetStrokes { glyph, .. } | Op::SetSegmentCurve { glyph, .. } => {
            let (Some(was), Some(there)) = (before.glyphs.get(glyph), target.glyphs.get(glyph))
            else {
                if before.glyphs.contains_key(glyph) {
                    keep(kept, glyph, KeptReason::NoSuchGlyph);
                }
                return None;
            };
            // The edited style draws the glyph with strokes alone, from
            // nothing: it had no strokes and no parts. A style that still
            // draws the glyph with parts kept them when the edited style
            // dropped its own, so those parts are the style's own. The style
            // keeps its drawing whole and does not draw the new strokes over
            // the old parts.
            let draws_from_nothing = matches!(op, Op::SetStrokes { strokes, .. } if !strokes.is_empty())
                && was.strokes.is_empty()
                && was.components.is_empty();
            if draws_from_nothing
                && there.strokes.is_empty()
                && !there.components.is_empty()
                && !there.baked
            {
                keep(kept, glyph, KeptReason::DrawnWithOwnParts);
                return None;
            }
            if let Some(dx) = skeleton_offset(was, there) {
                let moved = moved_op(op, target, dx);
                if moved.is_none() {
                    keep(kept, glyph, KeptReason::EditNotPlaced);
                }
                moved
            } else if there.baked {
                keep(kept, glyph, KeptReason::BakedOutline);
                None
            } else {
                keep(kept, glyph, KeptReason::OwnDrawing);
                None
            }
        }
        // A scale is stated against the drawing as it stands, so it reaches
        // each style whose strokes still follow the family, as a skeleton
        // edit does. That style scales its own drawing, and its advance
        // changes so that its own sidebearings stay.
        Op::TransformGlyph { glyph, .. } => {
            let (Some(was), Some(there)) = (before.glyphs.get(glyph), target.glyphs.get(glyph))
            else {
                if before.glyphs.contains_key(glyph) {
                    keep(kept, glyph, KeptReason::NoSuchGlyph);
                }
                return None;
            };
            if skeleton_offset(was, there).is_some() {
                Some(op.clone())
            } else if there.baked {
                keep(kept, glyph, KeptReason::BakedOutline);
                None
            } else {
                keep(kept, glyph, KeptReason::OwnDrawing);
                None
            }
        }
        // Shapes and placed marks are part of the drawing. An edit to them
        // reaches only a style that draws them the same way.
        Op::SetShapes { glyph, .. } | Op::SetComponents { glyph, .. } => {
            let (Some(was), Some(there)) = (before.glyphs.get(glyph), target.glyphs.get(glyph))
            else {
                if before.glyphs.contains_key(glyph) {
                    keep(kept, glyph, KeptReason::NoSuchGlyph);
                }
                return None;
            };
            // Dropping every part reaches a style that places the same parts
            // as the family: in the same places, or laid out for its own pen
            // from the same structure. A style that places the parts its own
            // way keeps them.
            if let Op::SetComponents { components, .. } = op
                && components.is_empty()
            {
                if there.components.is_empty() {
                    return None;
                }
                if family_offset(target, was, there).is_some() || composed_alike(was, there) {
                    return Some(op.clone());
                }
                if there.baked {
                    keep(kept, glyph, KeptReason::BakedOutline);
                } else {
                    keep(kept, glyph, KeptReason::PartsPlacedOwnWay);
                }
                return None;
            }
            if let Some(dx) = family_offset(target, was, there) {
                let moved = moved_op(op, target, dx);
                if moved.is_none() {
                    keep(kept, glyph, KeptReason::EditNotPlaced);
                }
                moved
            } else if there.baked {
                keep(kept, glyph, KeptReason::BakedOutline);
                None
            } else if glyph.starts_with(crate::model::MARK_PREFIX) {
                keep(kept, glyph, KeptReason::OwnMarkShape);
                None
            } else {
                keep(kept, glyph, KeptReason::OwnDrawing);
                None
            }
        }
        // An override is anchored to a stroke and measured in pen widths, so
        // it reaches every style that draws the glyph from the same strokes
        // and parts, whatever its pen, weight or spacing. A style that
        // overrides the outline its own way keeps its own overrides, as one
        // that draws the glyph its own way keeps its drawing.
        Op::SetOverrides { glyph, .. } => {
            let (Some(was), Some(there)) = (before.glyphs.get(glyph), target.glyphs.get(glyph))
            else {
                if before.glyphs.contains_key(glyph) {
                    keep(kept, glyph, KeptReason::NoSuchGlyph);
                }
                return None;
            };
            let same_parts = was
                .components
                .iter()
                .map(|c| &c.base)
                .eq(there.components.iter().map(|c| &c.base));
            if there.baked {
                keep(kept, glyph, KeptReason::BakedOutline);
                None
            } else if skeleton_offset(was, there).is_none() || !same_parts {
                keep(kept, glyph, KeptReason::OwnDrawing);
                None
            } else if there.overrides != was.overrides {
                keep(kept, glyph, KeptReason::OwnOverrides);
                None
            } else {
                Some(op.clone())
            }
        }
        Op::SetAnchors { glyph, .. } => {
            let (Some(was), Some(there)) = (before.glyphs.get(glyph), target.glyphs.get(glyph))
            else {
                return None;
            };
            // Anchors sit on the skeleton, so the slide to the place of the
            // style is the slide of the skeleton. It is read even when the
            // style scaled a mark or drew a shape of its own.
            let dx = skeleton_offset(was, there).unwrap_or(0.0);
            if same_anchors(&was.anchors, &there.anchors, dx) {
                moved_op(op, target, dx)
            } else {
                keep(kept, glyph, KeptReason::OwnAnchors);
                None
            }
        }
        // The name of the family, its version, and what it states about who
        // made it and how it is shared belong to every style. A style that
        // states otherwise takes what this edit set, and only that: a version
        // set on its own leaves the copyright line of a style as it is, and
        // the other way round. What the edit left as it was travels nowhere.
        // The name of a style stays its own: a rename of the style alone does
        // not travel.
        Op::SetInfo { info } => {
            let mut carried = target.info.clone();
            let mut any = false;
            macro_rules! carry_field {
                ($field:ident) => {
                    if info.$field != before.info.$field && info.$field != target.info.$field {
                        carried.$field = info.$field.clone();
                        any = true;
                    }
                };
            }
            carry_field!(family);
            carry_field!(version);
            carry_field!(copyright);
            carry_field!(license);
            carry_field!(license_url);
            carry_field!(designer);
            carry_field!(designer_url);
            carry_field!(manufacturer);
            carry_field!(manufacturer_url);
            any.then_some(Op::SetInfo { info: carried })
        }
        Op::AddGlyph { name, .. } => (!target.glyphs.contains_key(name)).then(|| op.clone()),
        // A glyph that others are built on leaves the style without breaking
        // them. Those that the edited style deleted with it were deleted
        // before it, and any that the style has of its own stay, each drawn as
        // it stands.
        Op::DeleteGlyph { name } => target.glyphs.contains_key(name).then(|| {
            let on_dependents = if relays {
                crate::dependents::OnDependents::Recompose
            } else {
                crate::dependents::OnDependents::Detach
            };
            crate::dependents::delete_op(target, name, on_dependents)
                .map_or_else(|_| op.clone(), |d| d.op)
        }),
        Op::DeriveGlyph { glyph } => {
            // Accepting a placeholder is a decision of the family. Every style
            // whose copy is still the same placeholder accepts it too.
            let (Some(was), Some(there)) = (before.glyphs.get(glyph), target.glyphs.get(glyph))
            else {
                return None;
            };
            if there.status != crate::model::GlyphStatus::Placeholder {
                None
            } else if follows_family(target, was, there) {
                Some(op.clone())
            } else {
                keep(kept, glyph, KeptReason::OwnDrawing);
                None
            }
        }
        Op::SetGlyphPen { glyph, pen } => {
            let (Some(was), Some(there)) = (before.glyphs.get(glyph), target.glyphs.get(glyph))
            else {
                if before.glyphs.contains_key(glyph) {
                    keep(kept, glyph, KeptReason::NoSuchGlyph);
                }
                return None;
            };
            // Clearing the pen leaves a style that has no pen of its own for
            // the glyph as it is: it already follows its style's pen.
            if pen.is_none() && there.pen.is_none() {
                return None;
            }
            let follows = match (&was.pen, &there.pen) {
                (None, None) => true,
                (Some(a), Some(b)) => same_pen(&pen_in_style(a, before, was, target, there), b),
                _ => false,
            };
            if !follows {
                let reason = if there.pen.is_some() {
                    KeptReason::OwnPen
                } else {
                    KeptReason::StylePen
                };
                keep(kept, glyph, reason);
                return None;
            }
            let pen = pen
                .as_ref()
                .map(|p| pen_in_style(p, before, was, target, there));
            (pen != there.pen).then(|| Op::SetGlyphPen {
                glyph: glyph.clone(),
                pen,
            })
        }
        // An alternate belongs to the family. Every style that has the glyph
        // and its base makes it an alternate, and the name of a set belongs to
        // every style.
        Op::SetAlternate { glyph, alternate } => {
            let base_there = alternate
                .as_ref()
                .is_none_or(|a| target.glyphs.contains_key(&a.of));
            if target.glyphs.contains_key(glyph) && base_there {
                Some(op.clone())
            } else {
                keep(kept, glyph, KeptReason::NoSuchGlyph);
                None
            }
        }
        Op::SetFeatureName { .. } => Some(op.clone()),
        // The phrases of the sample page belong to the family, so every
        // style prints the same ones.
        Op::SetSamplePhrases { .. } => Some(op.clone()),
        // What the ideographs aim at is the family's choice: a Bold drawn
        // with one pen beside a Regular of even colour would set two greys.
        // The style removes its own pen scales with it.
        Op::SetWeightPolicy { policy } => crate::weight_policy::choose(target, *policy).op,
        // A character composed from its structure is laid out in each style
        // with the style's own pen, so its parts never sit alike in two
        // styles. It follows the family while it is composed from the same
        // structure there, or still draws what the family drew. A style that
        // drew it by hand keeps its drawing.
        Op::SetStructure { glyph, .. } => {
            let (Some(was), Some(there)) = (before.glyphs.get(glyph), target.glyphs.get(glyph))
            else {
                if before.glyphs.contains_key(glyph) {
                    keep(kept, glyph, KeptReason::NoSuchGlyph);
                }
                return None;
            };
            let composed_alike = there.structure.is_some() && there.structure == was.structure;
            if composed_alike || follows_family(target, was, there) {
                Some(op.clone())
            } else {
                keep(kept, glyph, KeptReason::OwnDrawing);
                None
            }
        }
        // A glyph that serves as a position form does so in every style.
        Op::SetPositionForm { glyph, .. } => {
            if target.glyphs.contains_key(glyph) {
                Some(op.clone())
            } else {
                keep(kept, glyph, KeptReason::NoSuchGlyph);
                None
            }
        }
        // Whether the family is set vertically is a decision of the family.
        // The forms of each style are drawn from its own glyphs (the
        // RestoreGlyph of an alternate below).
        Op::SetVertical { .. } => Some(op.clone()),
        // Whether a letter joins is a decision of the family. Its forms are
        // drawn from the letter of this style.
        Op::SetGlyphJoins { glyph, joins } => {
            if !target.glyphs.contains_key(glyph) {
                keep(kept, glyph, KeptReason::NoSuchGlyph);
                return None;
            }
            match crate::cursive::set_join(target, glyph, *joins) {
                Ok(op) => Some(op),
                Err(_) => {
                    keep(kept, glyph, KeptReason::JoinFailed);
                    None
                }
            }
        }
        // A joined form is drawn from the style's own letter, so the drawing
        // of the edited style never reaches another style.
        Op::RestoreGlyph { glyph } if crate::cursive::JoinForm::of_glyph(glyph).is_some() => None,
        // A glyph that a shared change brings (an alternate, the fraction
        // slash, or a part of a small capital) reaches a style that lacks it.
        // An alternate that the same feature made before is drawn again. Each
        // is drawn with the style's own pen. A glyph that the style has in its
        // own way stays as it is.
        Op::RestoreGlyph { glyph } => {
            let there = target.glyphs.get(&glyph.name);
            let same_alternate =
                there.is_some_and(|t| t.alternate.is_some() && t.alternate == glyph.alternate);
            let parts_there = glyph
                .components
                .iter()
                .all(|c| target.glyphs.contains_key(&c.base))
                && glyph
                    .alternate
                    .as_ref()
                    .is_none_or(|a| target.glyphs.contains_key(&a.of));
            if !(there.is_none() || same_alternate) || !parts_there {
                if there.is_none() {
                    keep(kept, &glyph.name, KeptReason::LacksItsParts);
                }
                return None;
            }
            let mut drawn = glyph.clone();
            if !drawn.baked {
                if let Ok(seated) = crate::mark_seating::seated_components(target, &drawn) {
                    drawn.components = seated;
                }
                match crate::expand::expand_in(
                    target,
                    &drawn,
                    &crate::expand::ExpandOptions::default(),
                ) {
                    Ok(outline) => drawn.outline = outline,
                    Err(_) => {
                        keep(kept, &glyph.name, KeptReason::DrawingFailed);
                        return None;
                    }
                }
            }
            Some(Op::RestoreGlyph { glyph: drawn })
        }
        Op::SetUnicodes { glyph, .. }
        | Op::SetLigature { glyph, .. }
        | Op::SetShaping { glyph, .. }
        | Op::SetReordering { glyph, .. } => {
            if target.glyphs.contains_key(glyph) {
                Some(op.clone())
            } else {
                keep(kept, glyph, KeptReason::NoSuchGlyph);
                None
            }
        }
        _ => None,
    }
}

/// The glyph's own pen as it travels from the style `from` (where the glyph is
/// `from_glyph`) to the style `to` (where it is `to_glyph`). Its width keeps
/// its proportion to the pens that the glyph would follow in each style,
/// where each pen is the style's pen at the glyph's fraction there. So a pen
/// chosen in the Regular reaches the Bold as much heavier as the Bold draws
/// that glyph, including a held-back m. Shape, contrast, angle and join
/// travel as they are.
pub fn pen_in_style(
    pen: &Pen,
    from: &Font,
    from_glyph: &Glyph,
    to: &Font,
    to_glyph: &Glyph,
) -> Pen {
    let was = from.following_pen(from_glyph).width;
    let now = to.following_pen(to_glyph).width;
    let mut pen = pen.clone();
    if was > 0.0 && now > 0.0 {
        pen.width = (pen.width * now / was * 10.0).round() / 10.0;
    }
    pen
}

/// Two pens draw alike when they are the same kind and their numbers differ by
/// no more than saving and rounding to a tenth of a unit can cause.
fn same_pen(a: &Pen, b: &Pen) -> bool {
    a.shape == b.shape
        && a.join == b.join
        && (a.width - b.width).abs() < 0.25
        && (a.contrast - b.contrast).abs() < 1e-6
        && (a.angle_deg - b.angle_deg).abs() < 1e-6
        && (a.speed - b.speed).abs() < 1e-6
        && a.hairline == b.hairline
        && a.shade == b.shade
}

/// The op that makes `glyph` in the style `target` follow the family again.
/// It takes the skeleton, shapes, placed marks and anchors of the default
/// style, draws them with the style's own pen, and places them with the
/// style's own sidebearings. A baked copy is unbaked first. Refuses when the
/// glyph of the default style is itself baked, since there is no skeleton to
/// follow.
pub fn match_family(default: &Font, target: &Font, glyph: &str) -> Result<Op> {
    let family = default.glyph(glyph)?;
    let there = target.glyph(glyph)?;
    if family.baked {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{glyph}` is a baked outline in the family's first style; there is no skeleton to follow"),
        )
        .with_hint("Draw it with strokes in the first style (`glyph extract-strokes`), then match the family."));
    }
    if family_offset(target, family, there)
        .is_some_and(|dx| same_anchors(&family.anchors, &there.anchors, dx))
    {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{glyph}` already follows the family"),
        )
        .with_hint("Nothing to do; `glyph show --in-style <name>` says `overridden: false`."));
    }
    // A letter that is drawn to join lands whole, in one step: the drawing of
    // the family at the spacing of this style beside its body, with its joins
    // stretched or trimmed to the edges of this style. If it were set piece by
    // piece, the drawing would meet the advance of this style halfway and stop
    // joining as drawn.
    if target.monospace.is_none()
        && let Some(landed) = joined_from_family(default, target, family, there)?
    {
        return Ok(Op::Batch {
            label: Some(format!("match family: {glyph}")),
            ops: vec![Op::RestoreGlyph { glyph: landed }],
        });
    }
    let mut ops = Vec::new();
    if there.baked {
        ops.push(Op::Unbake {
            glyph: glyph.to_owned(),
        });
    }
    if family.strokes != there.strokes || there.baked {
        ops.push(Op::SetStrokes {
            glyph: glyph.to_owned(),
            strokes: family.strokes.clone(),
        });
    }
    if family.shapes != there.shapes {
        ops.push(Op::SetShapes {
            glyph: glyph.to_owned(),
            shapes: family.shapes.clone(),
        });
    }
    if family.components != there.components {
        ops.push(Op::SetComponents {
            glyph: glyph.to_owned(),
            components: family.components.clone(),
        });
    }
    if family.anchors != there.anchors {
        ops.push(Op::SetAnchors {
            glyph: glyph.to_owned(),
            anchors: family.anchors.clone(),
        });
    }
    // Spacing belongs to the style. The drawing of the family lands with the
    // sidebearings of this style, so it slides to the place of the style. A
    // mark, or any glyph of no width, is placed by where it is drawn and not by
    // its sidebearings. It keeps its advance (0) and the position of the
    // family, so a wider drawing can never push its advance below zero.
    if target.monospace.is_none()
        && there.advance > 0.0
        && !crate::parts::is_mark(target, glyph)
        && let Ok(Some((left, right))) = there.sidebearings()
    {
        // Read off the drawing of the family as it lands here, a side within
        // half a unit of the style's side is the same spacing measured on two
        // drawings (a stroke that slants a little more shows a hair more ink).
        // The style did not choose it. That side stays as the family has it,
        // so the drawing lands exactly.
        let mut landed = there.clone();
        landed.baked = false;
        landed.strokes = family.strokes.clone();
        landed.shapes = family.shapes.clone();
        landed.components = family.components.clone();
        landed.advance = family.advance;
        landed.outline =
            crate::expand::expand_in(target, &landed, &crate::expand::ExpandOptions::default())?;
        let drawn = landed.sidebearings()?;
        let chosen = |side: f64, drawn: Option<f64>| match drawn {
            Some(d) if (side - d).abs() < SAME_SPACING => None,
            _ => Some(side),
        };
        let left = chosen(left, drawn.map(|d| d.0));
        let right = chosen(right, drawn.map(|d| d.1));
        if left.is_some() || right.is_some() || family.advance != there.advance {
            ops.push(Op::SetSidebearings {
                glyph: glyph.to_owned(),
                left: left.or(drawn.map(|d| d.0)),
                right: right.or(drawn.map(|d| d.1)),
            });
        }
    }
    Ok(Op::Batch {
        label: Some(format!("match family: {glyph}")),
        ops,
    })
}

/// Two sidebearings closer than this, in font units, are one spacing.
const SAME_SPACING: f64 = 0.5;

/// The drawing of the family for a letter that is drawn to join, landed in the
/// style `target`: its skeleton, shapes, placed marks and anchors, drawn with
/// the pen of this style, with its body spaced as in this style. `None` when
/// the letter of the family is not drawn to join in this style.
fn joined_from_family(
    default: &Font,
    target: &Font,
    family: &crate::model::Glyph,
    there: &crate::model::Glyph,
) -> Result<Option<crate::model::Glyph>> {
    if !crate::cursive::spaced_by_joins(default, family) {
        return Ok(None);
    }
    // The drawing of the family on the advance of the family: its ends on its plugs.
    let mut landed = there.clone();
    landed.baked = false;
    landed.strokes = family.strokes.clone();
    landed.shapes = family.shapes.clone();
    landed.components = family.components.clone();
    landed.anchors = family.anchors.clone();
    landed.advance = family.advance;
    // The spacing of this style beside the body, read the way the family reads
    // it, even if the copy of this style came off its plugs. Otherwise the
    // spacing of the family.
    let sides = match crate::cursive::body_sidebearings_like(target, there, default, family)? {
        Some(sides) => Some(sides),
        None if crate::cursive::spaced_by_joins(target, there) => {
            crate::spacing::sidebearings_of(target, there)?
        }
        None => None,
    };
    // A side within half a unit of where the drawing of the family already puts
    // it is the same spacing read off two drawings (a stroke that slants a
    // little more shows a hair more ink beside it). It is not a spacing that
    // this style chose, so the drawing of the family lands exactly as it is.
    let drawn = crate::cursive::body_sidebearings(target, &landed)?;
    let chosen = |side: Option<f64>, drawn: Option<f64>| match (side, drawn) {
        (Some(s), Some(d)) if (s - d).abs() < SAME_SPACING => None,
        (side, _) => side,
    };
    let (left, right) = match sides {
        Some((l, r)) => (
            chosen(Some(l), drawn.map(|d| d.0)),
            chosen(Some(r), drawn.map(|d| d.1)),
        ),
        None => (None, None),
    };
    if left.is_none() && right.is_none() {
        // There is nothing to move: the drawing stands as the family draws it,
        // and its outline is drawn again in this style.
        landed.outline =
            crate::expand::expand_in(target, &landed, &crate::expand::ExpandOptions::default())?;
        return Ok(Some(landed));
    }
    crate::cursive::respaced_by_joins(target, &landed, left, right)
}

/// The pen of one glyph of a style, as numbers: what a comparison of the
/// weights of two styles needs to know of the glyph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GlyphPen {
    pub glyph: String,
    /// The glyph's first code point, to name it in a message.
    pub char: Option<char>,
    /// The width of the pen that the glyph is drawn with ([`Font::pen_of`]).
    pub width: f64,
    /// The width of its style's pen, before the glyph's fraction of it.
    pub whole: f64,
    /// Whether the glyph has a pen of its own.
    pub own: bool,
}

/// The pen of every glyph of a style that is drawn with a pen, in the font's
/// order. A baked glyph and an empty one are left out. Only stored numbers
/// are read: a fraction that the expander derives for an ideograph from its
/// white is not counted, and nothing is drawn. It is small and cheap to keep,
/// so a review of one style can compare its pens with another style's
/// without reading that whole style.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct StylePens {
    pub glyphs: Vec<GlyphPen>,
}

impl StylePens {
    pub fn of(font: &Font) -> Self {
        let glyphs = font
            .ordered_glyphs()
            .filter(|g| !g.baked && (!g.strokes.is_empty() || !g.components.is_empty()))
            .map(|g| GlyphPen {
                glyph: g.name.clone(),
                char: g.unicodes.first().copied(),
                width: font.pen_of(g).width,
                whole: font.style_of(g).pen.width,
                own: g.pen.is_some(),
            })
            .collect();
        StylePens { glyphs }
    }
}

/// A glyph that the heavier style of a pair draws with a thinner pen than the
/// lighter style does. Widths are in font units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ThinnerPen {
    pub glyph: String,
    /// The width of the glyph's pen in the heavier style.
    pub heavier: f64,
    /// The width of the glyph's pen in the lighter style.
    pub lighter: f64,
}

/// Every glyph that a heavier style draws with a thinner pen than a lighter
/// style of the family does, as one finding for the pair of styles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WeightInversion {
    #[serde(flatten)]
    pub finding: crate::Finding,
    /// The name of the heavier style.
    pub heavier: String,
    /// The name of the lighter style.
    pub lighter: String,
    /// Every such glyph, in the font's order.
    pub glyphs: Vec<ThinnerPen>,
}

/// How many glyphs the message of a [`WeightInversion`] names.
const NAMED_IN_MESSAGE: usize = 3;

/// The glyphs that the style `heavier` draws with a thinner pen than the style
/// `lighter` does, each style given by its name and its [`StylePens`]. The
/// caller decides which style is heavier, by the weight of each style.
/// `None` when every glyph is at least as heavy in the heavier style.
///
/// Thin pens can read better in complex characters at small sizes, so the
/// finding is low and asks whether the inversion is on purpose.
pub fn weight_inversion(
    heavier: (&str, &StylePens),
    lighter: (&str, &StylePens),
) -> Option<WeightInversion> {
    let ((heavy_name, heavy), (light_name, light)) = (heavier, lighter);
    let light_pens: std::collections::HashMap<&str, &GlyphPen> =
        light.glyphs.iter().map(|p| (p.glyph.as_str(), p)).collect();
    let mut thinner: Vec<(&GlyphPen, &GlyphPen)> = Vec::new();
    for h in &heavy.glyphs {
        // A quarter of a unit is what saving and rounding can move a width by.
        if let Some(l) = light_pens.get(h.glyph.as_str())
            && h.width + 0.25 < l.width
        {
            thinner.push((h, l));
        }
    }
    let &(first, first_light) = thinner.first()?;
    let n = thinner.len();
    let named: Vec<String> = thinner
        .iter()
        .take(NAMED_IN_MESSAGE)
        .map(|(h, l)| {
            let shown = h.char.map_or_else(|| h.glyph.clone(), String::from);
            format!("{shown} at {:.1} units against {:.1}", h.width, l.width)
        })
        .collect();
    let rest = if n > NAMED_IN_MESSAGE {
        ", and others. `glyphs` lists every one"
    } else {
        ""
    };
    let message = format!(
        "{heavy_name} is the heavier style, but it draws {n} {word} with a thinner pen than {light_name} does: {named}{rest}. Is that on purpose?",
        word = if n == 1 { "glyph" } else { "glyphs" },
        named = named.join(", "),
    );
    Some(WeightInversion {
        finding: crate::Finding {
            code: "weight_inverted".into(),
            severity: crate::Severity::Low,
            message,
            fix: heavier_fix(heavy_name, first, first_light),
        },
        heavier: heavy_name.to_owned(),
        lighter: light_name.to_owned(),
        glyphs: thinner
            .iter()
            .map(|(h, l)| ThinnerPen {
                glyph: h.glyph.clone(),
                heavier: h.width,
                lighter: l.width,
            })
            .collect(),
    })
}

/// The command that draws a glyph heavier again in the style `style`. A pen
/// of the glyph's own is cleared, so the glyph follows the style's pen.
/// Otherwise the glyph takes the fraction of the pen that it has in the
/// lighter style, so it is as much heavier as the style is.
fn heavier_fix(style: &str, heavy: &GlyphPen, light: &GlyphPen) -> String {
    let name = &heavy.glyph;
    let style = if style.contains(char::is_whitespace) {
        format!("'{style}'")
    } else {
        style.to_owned()
    };
    if heavy.own {
        return format!("glyph clear-pen {name} --in-style {style}");
    }
    let scale = if light.whole > 0.0 {
        (light.width / light.whole * 100.0).round() / 100.0
    } else {
        1.0
    };
    format!("glyph set-pen-scale {name} --scale {scale} --in-style {style}")
}

/// How many whites each glyph of a style keeps open: the holes in its outline that a reader
/// can see. A hole smaller than the review's speck, or thinner than its sliver, does not
/// count (see `outline_checks::SPECK` and `outline_checks::THIN`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct StyleWhites {
    pub glyphs: Vec<GlyphWhites>,
}

/// The whites of one glyph, as [`StyleWhites`] counts them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GlyphWhites {
    pub glyph: String,
    pub char: Option<char>,
    pub whites: usize,
}

impl StyleWhites {
    /// Count the whites of every glyph that has an outline. The glyphs are counted apart
    /// from each other, so they are counted in parallel.
    pub fn of(font: &Font) -> crate::Result<Self> {
        use rayon::prelude::*;
        let drawn: Vec<&Glyph> = font
            .ordered_glyphs()
            .filter(|g| !g.outline.is_empty())
            .collect();
        let glyphs = drawn
            .par_iter()
            .map(|g| {
                let pen = font.pen_of(g).width;
                let least_area = (pen * crate::outline_checks::SPECK).powi(2);
                let least_thickness = pen * crate::outline_checks::THIN;
                let path = crate::outline_checks::outline_of(g)?;
                let whites = crate::outline_checks::rings(&path)
                    .iter()
                    .filter(|r| {
                        r.hole
                            && r.area.abs() >= least_area
                            && r.perimeter > 0.0
                            && 2.0 * r.area.abs() / r.perimeter >= least_thickness
                    })
                    .count();
                Ok(GlyphWhites {
                    glyph: g.name.clone(),
                    char: g.unicodes.first().copied(),
                    whites,
                })
            })
            .collect::<crate::Result<Vec<_>>>()?;
        Ok(StyleWhites { glyphs })
    }
}

/// A glyph in which the heavier style of a pair keeps fewer whites open than the lighter
/// style does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FewerWhites {
    pub glyph: String,
    /// The whites that the glyph keeps open in the heavier style.
    pub heavier: usize,
    /// The whites that it keeps open in the lighter style.
    pub lighter: usize,
}

/// Every glyph in which a heavier style closes whites that a lighter style of the family
/// keeps open, as one finding for the pair of styles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ClosedWhites {
    #[serde(flatten)]
    pub finding: crate::Finding,
    /// The name of the heavier style.
    pub heavier: String,
    /// The name of the lighter style.
    pub lighter: String,
    /// Every such glyph, most whites closed first.
    pub glyphs: Vec<FewerWhites>,
}

/// The glyphs in which the style `heavier` keeps fewer whites open than the style
/// `lighter`, each style given by its name and its [`StyleWhites`]. The caller decides
/// which style is heavier, by the weight of each style. `None` when the heavier style
/// keeps every white.
///
/// The heavier pen closes a white where the strokes stand closer than it can draw them
/// apart, and narrowing within the pen cannot open it. Only more room can: the finding asks
/// for a look at those characters, and its fix sets them in both styles.
pub fn closed_whites(
    heavier: (&str, &StyleWhites),
    lighter: (&str, &StyleWhites),
) -> Option<ClosedWhites> {
    let ((heavy_name, heavy), (light_name, light)) = (heavier, lighter);
    let light_whites: std::collections::HashMap<&str, &GlyphWhites> =
        light.glyphs.iter().map(|w| (w.glyph.as_str(), w)).collect();
    let mut fewer: Vec<(&GlyphWhites, usize)> = heavy
        .glyphs
        .iter()
        .filter_map(|h| {
            let l = light_whites.get(h.glyph.as_str())?;
            (h.whites < l.whites).then_some((h, l.whites))
        })
        .collect();
    // Most whites closed first; the font's order among equals.
    fewer.sort_by_key(|(h, l)| std::cmp::Reverse(l - h.whites));
    let n = fewer.len();
    let &(first, _) = fewer.first()?;
    let shown = |w: &GlyphWhites| w.char.map_or_else(|| w.glyph.clone(), String::from);
    let named: Vec<String> = fewer
        .iter()
        .take(NAMED_IN_MESSAGE)
        .map(|(h, l)| format!("{} keeps {} of {l}", shown(h), h.whites))
        .collect();
    let rest = if n > NAMED_IN_MESSAGE {
        ", and others. `glyphs` lists every one"
    } else {
        ""
    };
    let message = format!(
        "{heavy_name} closes whites that {light_name} keeps open in {n} {word}: {named}{rest}. Its pen cannot open them: the parts need more room.",
        word = if n == 1 { "glyph" } else { "glyphs" },
        named = named.join(", "),
    );
    // The fix sets the characters with the most whites closed in both styles, so a person
    // sees them side by side.
    let text: String = fewer.iter().take(24).filter_map(|(h, _)| h.char).collect();
    let quote = |style: &str| {
        if style.contains(char::is_whitespace) {
            format!("'{style}'")
        } else {
            style.to_owned()
        }
    };
    let fix = if text.is_empty() {
        format!(
            "glyph review {} --in-style {}",
            first.glyph,
            quote(heavy_name)
        )
    } else {
        format!(
            "render rows {text} --row style:{} --row style:{} --size 96 --out closed-whites.png",
            quote(light_name),
            quote(heavy_name)
        )
    };
    Some(ClosedWhites {
        finding: crate::Finding {
            code: "whites_closed".into(),
            severity: crate::Severity::Low,
            message,
            fix,
        },
        heavier: heavy_name.to_owned(),
        lighter: light_name.to_owned(),
        glyphs: fewer
            .iter()
            .map(|(h, l)| FewerWhites {
                glyph: h.glyph.clone(),
                heavier: h.whites,
                lighter: *l,
            })
            .collect(),
    })
}

// Why not the CLI or the UI: moves up to the CLI: each reply's `styles` names what reached
// each style and what it kept, as override_propagation.rs reads it. Only the last test stays:
// the CLI meets only some of the kept reasons.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::{Anchor, Stroke, SvgPath};

    fn font_with(strokes: &[(&str, &str)]) -> Font {
        let mut font = Font::new("F", "Regular", crate::model::Metrics::default());
        for (name, d) in strokes {
            let mut g = Glyph::new(*name, Vec::new(), 500.0);
            g.strokes = vec![Stroke {
                flourish: None,
                id: "s".into(),
                role: crate::model::StrokeRole::Stem,
                skeleton: SvgPath::new(*d),
                start: None,
                end: None,
                width: Default::default(),
            }];
            font.insert_glyph(g);
        }
        font
    }

    #[test]
    fn a_skeleton_edit_reaches_a_style_that_follows_and_skips_one_that_does_not() {
        let regular = font_with(&[("l", "M 100 0 L 100 700"), ("i", "M 100 0 L 100 500")]);
        let mut bold = regular.clone();
        // Bold drew i its own way: a slanted stem, not the same stem moved.
        bold.glyphs.get_mut("i").unwrap().strokes[0].skeleton = SvgPath::new("M 120 0 L 140 500");
        let moved = |g: &str| Op::SetStrokes {
            glyph: g.into(),
            strokes: vec![Stroke {
                skeleton: SvgPath::new("M 90 0 L 90 700"),
                ..regular.glyphs[g].strokes[0].clone()
            }],
        };
        let op = Op::Batch {
            label: None,
            ops: vec![moved("l"), moved("i")],
        };
        let carried = carry(&op, &regular, &bold).unwrap();
        // Only l travels, and an unlabelled batch of one is just that op.
        assert_eq!(carried.op, Some(moved("l")));
        assert_eq!(carried.kept.len(), 1);
        assert_eq!(carried.kept[0].glyph, "i");
    }

    #[test]
    fn a_respaced_style_follows_with_its_own_offset() {
        let regular = font_with(&[("l", "M 100 0 L 100 700"), ("i", "M 100 0 L 100 500")]);
        let mut bold = regular.clone();
        for g in ["l", "i"] {
            bold.glyphs.get_mut(g).unwrap().shift_x(30.0).unwrap();
        }
        // Bold also moved one end of the stem of i, which makes a new drawing.
        bold.glyphs.get_mut("i").unwrap().strokes[0].skeleton = SvgPath::new("M 130 0 L 131 500");
        assert_eq!(
            family_offset(&bold, &regular.glyphs["l"], &bold.glyphs["l"]),
            Some(30.0)
        );
        assert_eq!(
            family_offset(&bold, &regular.glyphs["i"], &bold.glyphs["i"]),
            None
        );
        let moved = |g: &str, x: f64| Op::SetStrokes {
            glyph: g.into(),
            strokes: vec![Stroke {
                skeleton: SvgPath::new(format!("M {x} 0 L {x} 700")),
                ..regular.glyphs[g].strokes[0].clone()
            }],
        };
        let op = Op::Batch {
            label: None,
            ops: vec![moved("l", 90.0), moved("i", 90.0)],
        };
        let carried = carry(&op, &regular, &bold).unwrap();
        let Some(Op::SetStrokes { glyph, strokes }) = carried.op else {
            panic!("only l travels");
        };
        assert_eq!(glyph, "l");
        assert!(same_path_moved(
            &SvgPath::new("M 90 0 L 90 700"),
            &strokes[0].skeleton,
            30.0
        ));
        assert_eq!(carried.kept.len(), 1);
        assert_eq!(carried.kept[0].glyph, "i");
    }

    #[test]
    fn a_style_op_stays_in_its_style() {
        let regular = font_with(&[("l", "M 100 0 L 100 700")]);
        let op = Op::SetAdvance {
            glyph: "l".into(),
            advance: 600.0,
        };
        assert!(!is_shared(&op));
        assert_eq!(carry(&op, &regular, &regular).unwrap(), Carried::default());
    }

    #[test]
    fn matching_the_family_brings_the_skeleton_back() {
        let regular = font_with(&[("l", "M 100 0 L 100 700")]);
        let mut bold = regular.clone();
        bold.glyphs.get_mut("l").unwrap().strokes[0].skeleton = SvgPath::new("M 130 0 L 100 700");
        let op = match_family(&regular, &bold, "l").unwrap();
        apply(&mut bold, &op).unwrap();
        assert!(follows_family(
            &bold,
            &regular.glyphs["l"],
            &bold.glyphs["l"]
        ));
        assert!(match_family(&regular, &bold, "l").is_err());
    }

    /// `i` on a stem, with its dot as a seated mark (`_mark.dot`). Bold slid the
    /// stem sideways and scaled the dot, which is the style's own mark. So the
    /// glyph is overridden, but its skeleton still follows the family's.
    fn dotted_i() -> (Font, Font) {
        let mut regular = Font::new("F", "Regular", crate::model::Metrics::default());
        let mut dot = Glyph::new("_mark.dot", Vec::new(), 0.0);
        dot.anchors = vec![Anchor {
            name: "_top".into(),
            x: 0.0,
            y: 0.0,
        }];
        regular.insert_glyph(dot);
        let mut i = Glyph::new("i", Vec::new(), 500.0);
        i.strokes = vec![Stroke {
            flourish: None,
            id: "stem".into(),
            role: crate::model::StrokeRole::Stem,
            skeleton: SvgPath::new("M 100 0 L 100 500"),
            start: None,
            end: None,
            width: Default::default(),
        }];
        i.anchors = vec![Anchor {
            name: "top".into(),
            x: 100.0,
            y: 500.0,
        }];
        i.components = vec![Component {
            base: "_mark.dot".into(),
            transform: [1.0, 0.0, 0.0, 1.0, 100.0, 500.0],
        }];
        regular.insert_glyph(i);
        let mut bold = regular.clone();
        let bold_i = bold.glyphs.get_mut("i").unwrap();
        bold_i.strokes[0].skeleton = SvgPath::new("M 130 0 L 130 500");
        bold_i.anchors[0].x = 130.0;
        bold_i.components[0].transform = [1.25, 0.0, 0.0, 1.25, 130.0, 500.0];
        (regular, bold)
    }

    #[test]
    fn a_skeleton_edit_reaches_a_style_that_scaled_the_mark_but_kept_the_skeleton() {
        let (regular, bold) = dotted_i();
        // The scaled mark makes the drawing Bold's own, but the skeleton still
        // follows, slid by the spacing of Bold.
        assert_eq!(
            family_offset(&bold, &regular.glyphs["i"], &bold.glyphs["i"]),
            None
        );
        assert_eq!(
            skeleton_offset(&regular.glyphs["i"], &bold.glyphs["i"]),
            Some(30.0)
        );
        let moved = Op::SetStrokes {
            glyph: "i".into(),
            strokes: vec![Stroke {
                skeleton: SvgPath::new("M 90 0 L 90 500"),
                ..regular.glyphs["i"].strokes[0].clone()
            }],
        };
        let mut kept = Vec::new();
        let carried = carry_one(&moved, &regular, &bold, &mut kept, false);
        let Some(Op::SetStrokes { glyph, strokes }) = carried else {
            panic!("the skeleton edit should reach Bold");
        };
        assert_eq!(glyph, "i");
        assert!(kept.is_empty(), "{kept:?}");
        assert!(same_path_moved(
            &SvgPath::new("M 90 0 L 90 500"),
            &strokes[0].skeleton,
            30.0
        ));
    }

    #[test]
    fn a_shape_edit_stays_out_of_a_style_that_scaled_the_mark() {
        let (regular, bold) = dotted_i();
        let op = Op::SetShapes {
            glyph: "i".into(),
            shapes: Vec::new(),
        };
        let mut kept = Vec::new();
        assert_eq!(carry_one(&op, &regular, &bold, &mut kept, false), None);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].glyph, "i");
    }

    #[test]
    fn an_anchor_edit_follows_the_skeleton_slide_past_a_scaled_mark() {
        let (regular, bold) = dotted_i();
        let op = Op::SetAnchors {
            glyph: "i".into(),
            anchors: vec![Anchor {
                name: "top".into(),
                x: 110.0,
                y: 500.0,
            }],
        };
        let mut kept = Vec::new();
        let carried = carry_one(&op, &regular, &bold, &mut kept, false);
        let Some(Op::SetAnchors { glyph, anchors }) = carried else {
            panic!("the anchor edit should reach Bold");
        };
        assert_eq!(glyph, "i");
        assert!(kept.is_empty(), "{kept:?}");
        assert_eq!(anchors.len(), 1);
        assert_eq!(anchors[0].name, "top");
        assert!((anchors[0].x - 140.0).abs() < 1e-9, "{}", anchors[0].x);
        assert_eq!(anchors[0].y, 500.0);
    }

    // Unit: each reason is written twice, as its JSON and as its words. The
    // CLI tests reach a few reasons, so only here are all of them compared.
    #[test]
    fn every_kept_reason_reads_the_same_in_json_and_in_words() {
        for reason in KeptReason::ALL {
            let json = serde_json::to_value(reason).unwrap();
            assert_eq!(json, reason.as_str(), "{reason:?}");
            let back: KeptReason = serde_json::from_value(json).unwrap();
            assert_eq!(back, reason);
        }
    }
}
