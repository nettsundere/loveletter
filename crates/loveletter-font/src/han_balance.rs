//! Optical balance of a Han set, done by the tool. This module measures
//! where each character's face sits in its em cell, how large it is, and how
//! open its centre (中宫) is. It reads these off the ink, and sets them as a
//! shipping face sets them. `font balance` moves, scales and spaces the
//! drawn characters. `font review` names the ones that are off
//! (`off_centre`, and `face_off` and `inner_space` from the evenness
//! measures).
//!
//! **Where the face sits.** A Han face is centred in its em cell, and then
//! pulled a little against its weight. A character heavy at the top (下 丁)
//! sits a little lower, and one heavy on the left sits a little to the
//! right. So the eye takes its centre of gravity for the middle of the
//! cell, and the face does not leave the line. On shipping faces, the pull
//! is about a quarter of the way. (This compares the centre of the face
//! with the centre of gravity of the ink, over cjk-basic's characters.)
//! - Hiragino Sans GB: 0.32 across and 0.17 down.
//! - STHeiti: 0.29 down.
//! - cjk-basic as drawn: 0.24 across and 0.04 down, with its faces 7 units
//!   right of the middle on the median.
//!
//! The pull is [`PULL`]. It is never more than the slack that a composed
//! part may move ([`SLACK`], 3% of the em, as composition moves a part's
//! centre of gravity). The face stays inside the band of the em that a
//! text face fills.
//!
//! **How large.** A face larger or smaller than the set's is scaled to the
//! set's size by the `face_off` rule. A boxy face (口 国 日 look larger than
//! an open character of the same face) is drawn slightly smaller, whatever
//! its size is now, and never larger. So a boxy part looks the right size
//! where it stands alone. Every character that places it keeps its ink,
//! because the inverse scale compensates its component.
//!
//! **How open.** When a face's centre is more crowded than the set's, its
//! parts (its components, or a component beside its own strokes) are
//! spaced apart. So the 中宫 opens to match the set's without changing the
//! whole face. A crowded centre drawn entirely in its own strokes has no
//! gap to open, and the review names it `inner_space_closed` for a redraw.
//!
//! What is moved: a character's own strokes, its parts and its shapes, or a
//! baked outline. These are left alone, each with the reason:
//! - a composed character, which is laid out by its structure (the
//!   composition already centres its parts by their weight);
//! - a part that other characters are built from, which would move in each
//!   of them (only a boxy part is scaled, never moved);
//! - a placeholder, which belongs to the template.

use std::collections::BTreeSet;

use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape, Vec2};
use schemars::JsonSchema;
use serde::Serialize;

use crate::han_evenness::{
    FACE_OVER, FACE_UNDER, HanSet, INNER_CLOSED, LeftAlone, outline_path, spaceable,
};
use crate::model::{Font, Glyph, GlyphStatus, SvgPath};
use crate::ops::Op;
use crate::review::{Finding, Severity};
use crate::{Error, ErrorCode, Result};

/// How far a face is pulled off the centre of its cell against its weight:
/// this fraction of the way from the centre of the face to the centre of
/// gravity of its ink, mirrored (see the module's notes).
pub const PULL: f64 = 0.25;

/// The most that the pull may move a face off the centre of its cell, as a
/// fraction of the em: the slack that composition gives a part
/// (`han_structure`'s 3%).
pub const SLACK: f64 = 0.03;

/// The band of the em that a balanced face stays inside, per axis: the
/// fraction (字面) that composition fills.
pub const BAND: f64 = crate::han_structure::FACE_SHARE;

/// A move under this fraction of the em is not worth making. The eye does
/// not see it, and skipping such moves is what lets `font balance` settle:
/// `font even` moves a face's centre by a few units when it sets the pen
/// fractions, and the next `font balance` leaves that alone. The review
/// names a face off its place from [`OFF_CENTRE`], further out.
pub const LEAST_MOVE: f64 = 0.02;

/// `font review` names a face this far off where it should sit (a fraction
/// of the em). This is more than a shipping face shows: Hiragino Sans GB's
/// faces sit within 0.025 of where the rule puts them, for nine characters
/// in ten.
pub const OFF_CENTRE: f64 = 0.03;

/// The most rounds of moving and measuring again that `font balance` makes.
/// A stroke's ink does not scale with its skeleton, so a scaled face ends
/// up close, and the next round covers the rest.
const PASSES: usize = 3;

/// Where an outline's ink is, as the balance measures it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ink {
    face: Rect,
    gravity: Point,
}

/// The centre of gravity of the area that an outline encloses. Holes, wound
/// the other way, count against it. `None` for an outline with no area.
fn centre_of_gravity(path: &BezPath) -> Option<Point> {
    let (mut area, mut cx, mut cy) = (0.0, 0.0, 0.0);
    let mut start: Option<Point> = None;
    let mut last: Option<Point> = None;
    let mut edge = |a: Point, b: Point| {
        let cross = a.x * b.y - b.x * a.y;
        area += cross;
        cx += (a.x + b.x) * cross;
        cy += (a.y + b.y) * cross;
    };
    kurbo::flatten(path.iter(), 0.5, |el| match el {
        PathEl::MoveTo(p) => {
            if let (Some(s), Some(l)) = (start, last) {
                edge(l, s);
            }
            start = Some(p);
            last = Some(p);
        }
        PathEl::LineTo(p) => {
            if let Some(l) = last {
                edge(l, p);
            }
            last = Some(p);
        }
        PathEl::ClosePath => {
            if let (Some(s), Some(l)) = (start, last) {
                edge(l, s);
            }
            last = start;
        }
        _ => {}
    });
    if let (Some(s), Some(l)) = (start, last) {
        edge(l, s);
    }
    (area.abs() > 1e-6).then(|| Point::new(cx / (3.0 * area), cy / (3.0 * area)))
}

fn ink_of(glyph: &Glyph) -> Result<Option<Ink>> {
    let path = outline_path(glyph)?;
    let face = path.bounding_box();
    if !(face.width() > 0.0 && face.height() > 0.0) {
        return Ok(None);
    }
    Ok(centre_of_gravity(&path).map(|gravity| Ink { face, gravity }))
}

/// The raw optical bias of a glyph's ink: how far, in font units, its centre
/// of gravity sits from the middle of its em cell, `[across, up]` (positive
/// right and up). `None` for a glyph with no area. `font balance` reads the
/// same centre of gravity. Here it is reported as drawn, before the balance
/// rule adds its pull of a quarter against the weight.
pub fn mass_center_bias(font: &Font, glyph: &Glyph) -> Result<Option<Vec2>> {
    let Some(ink) = ink_of(glyph)? else {
        return Ok(None);
    };
    let cell = cell(font, glyph);
    Ok(Some(ink.gravity - cell.center()))
}

/// The em cell that a character stands in.
fn cell(font: &Font, glyph: &Glyph) -> Rect {
    let width = crate::han_structure::em_width(font, Some(glyph));
    // An ideograph stands on the ideographic em. Any other glyph's cell
    // starts at the descender, as the qualities measure every face.
    if font.full_width(glyph) {
        crate::han_structure::ideographic_em(font, width)
    } else {
        let d = font.metrics.descender;
        Rect::new(0.0, d, width, d + f64::from(font.metrics.upm))
    }
}

/// Where the face of `ink` should be centred in `cell`: the cell's centre,
/// pulled against the weight by [`PULL`] within [`SLACK`].
fn wanted_centre(cell: Rect, ink: &Ink, em: f64) -> Point {
    let lean = ink.gravity - ink.face.center();
    let pull = |v: f64| (-PULL * v).clamp(-SLACK * em, SLACK * em);
    cell.center() + Vec2::new(pull(lean.x), pull(lean.y))
}

/// The move that brings a face to `want`, limited so that the face stays
/// inside the band of the cell. On an axis where the face is wider than the
/// band, the move centres it.
fn held_move(cell: Rect, face: Rect, want: Point) -> Vec2 {
    let band = Rect::from_center_size(cell.center(), (cell.width() * BAND, cell.height() * BAND));
    let axis = |want: f64, centre: f64, lo: f64, hi: f64, face_lo: f64, face_hi: f64, mid: f64| {
        let d = want - centre;
        let (from, to) = (lo - face_lo, hi - face_hi);
        if from <= to {
            d.clamp(from, to)
        } else {
            mid - centre
        }
    };
    let c = face.center();
    Vec2::new(
        axis(
            want.x,
            c.x,
            band.x0,
            band.x1,
            face.x0,
            face.x1,
            band.center().x,
        ),
        axis(
            want.y,
            c.y,
            band.y0,
            band.y1,
            face.y0,
            face.y1,
            band.center().y,
        ),
    )
}

/// How far, in font units, the face of `glyph` is from where it should sit;
/// `None` for a glyph with no ink.
fn off_by(font: &Font, glyph: &Glyph) -> Result<Option<Vec2>> {
    let Some(ink) = ink_of(glyph)? else {
        return Ok(None);
    };
    let cell = cell(font, glyph);
    let want = wanted_centre(cell, &ink, f64::from(font.metrics.upm));
    Ok(Some(held_move(cell, ink.face, want)))
}

/// One character that `font balance` moved or scaled.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Balanced {
    pub glyph: String,
    #[serde(rename = "char", skip_serializing_if = "Option::is_none")]
    pub ch: Option<char>,
    /// How far its face moved, in font units, `[across, up]`.
    pub moved: [f64; 2],
    /// How much its face was scaled, `[across, down]`; `[1, 1]` for a move
    /// alone.
    pub scaled: [f64; 2],
    /// Its face, `[width, height]` as fractions of the em, before and after.
    pub face_before: [f64; 2],
    pub face_after: [f64; 2],
    /// How far the face was from where it should sit, in font units,
    /// before and after (`[across, up]`).
    pub off_before: [f64; 2],
    pub off_after: [f64; 2],
}

/// What `font balance` did: every character moved or scaled, as one undo
/// step.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct BalanceChange {
    /// How many ideographs were measured.
    pub measured: usize,
    pub balanced: Vec<Balanced>,
    /// Characters left as they were, and why.
    pub left: Vec<LeftAlone>,
    /// How many of the movable characters were off where they should sit by
    /// more than [`OFF_CENTRE`] of the em, before and after.
    pub off_centre_before: usize,
    pub off_centre_after: usize,
    /// How many faces were larger or smaller than the set's (`face_off`),
    /// before and after.
    pub face_off_before: usize,
    pub face_off_after: usize,
    /// Characters whose face is off the set's but that were only moved. If
    /// they were scaled, two of their parts would come within a crack of each
    /// other, so their drawing must change instead.
    pub held: Vec<LeftAlone>,
    /// How many rounds of moving and measuring it took.
    pub passes: usize,
    /// All of the changes as one undo step; `None` when nothing needed to
    /// change.
    #[serde(skip)]
    pub op: Option<Op>,
}

/// The names of the glyphs that other glyphs place as parts.
pub(crate) fn parts_in_use(font: &Font) -> BTreeSet<&str> {
    font.glyphs
        .values()
        .flat_map(|g| g.components.iter().map(|c| c.base.as_str()))
        .collect()
}

/// The reason why a part is left alone: every character built from it places
/// its one drawing, so moving it moves it in each of them.
const PART_WHY: &str = "a part other characters are built from: moving it would move it in each";

/// Why `glyph` is left as it is, or `None` when the balance may move it.
fn left_why(glyph: &Glyph, parts: &BTreeSet<&str>) -> Option<&'static str> {
    if glyph.status == GlyphStatus::Placeholder {
        Some("still the template's placeholder: glyph derive accepts it")
    } else if glyph.structure.is_some() {
        Some("composed from its structure, which lays it out: glyph compose --redraw")
    } else if parts.contains(glyph.name.as_str()) {
        Some(PART_WHY)
    } else if glyph.position_form.is_some() {
        Some("a position form, drawn for its slot")
    } else if !glyph.baked && glyph.strokes.is_empty() && glyph.components.is_empty() {
        Some("has no strokes or parts to move")
    } else {
        None
    }
}

/// The rule sets only a full character (a face at least half an em each
/// way) in its cell. A radical, a bar or a top form drawn as a character of
/// its own (亠 䒑 爫) keeps the place that it is drawn in, high in the cell,
/// as shipping faces keep it.
fn full_character(m: &crate::han_evenness::HanGlyphMeasure) -> bool {
    m.face_width >= 0.5 && m.face_height >= 0.5
}

/// Whether `glyph` is a character of the common blocks (the BMP's
/// ideographs). A character beyond them (Extension B and up) in a Han set is
/// most often a part kept for composition, drawn for its slot (𦥯 is the top
/// of 學).
fn common(glyph: &Glyph) -> bool {
    glyph.unicodes.iter().all(|c| u32::from(*c) <= 0xFFFF)
}

const RARE_PART: &str = "beyond the common blocks (Extension B and up), most often a part drawn for its slot: name it to balance it";

const FULL_ONLY: &str = "not a full character (a radical, a bar, a top form): it keeps the place it is drawn in; name it to balance it";

/// The face scale that `font balance` applies to `glyph` (`[1, 1]` when its
/// face is where the set draws it), as a scale of its ink.
///
/// An open face larger or smaller than the set's is scaled to the set's
/// size, as the `face_off` remark measures it. A boxy face is drawn slightly
/// smaller than the open face, whatever its size is now, as shipping faces
/// draw 口 国 日. Once it is past the boxy size by more than [`LEAST_MOVE`],
/// it is scaled down to that size. It is never scaled up: a box drawn small
/// on purpose (口) keeps its size, and `face_off` names it when it looks too
/// small.
fn face_scale(set: &HanSet, name: &str) -> [f64; 2] {
    let (Some(m), true) = (set.get(name), set.judges()) else {
        return [1.0, 1.0];
    };
    let (want_w, want_h) = set.expected_face(m);
    let over = (m.face_width - want_w).max(m.face_height - want_h);
    let under = (want_w - m.face_width).min(want_h - m.face_height);
    if m.boxy {
        if over > LEAST_MOVE {
            [
                (want_w / m.face_width).min(1.0),
                (want_h / m.face_height).min(1.0),
            ]
        } else {
            [1.0, 1.0]
        }
    } else if over > FACE_OVER {
        [
            (want_w / m.face_width).min(1.0),
            (want_h / m.face_height).min(1.0),
        ]
    } else if under > FACE_UNDER {
        [want_w / m.face_width, want_h / m.face_height]
    } else {
        [1.0, 1.0]
    }
}

/// Whether the face of `name` is off the set's, as the `face_off` remark
/// measures it (with the review's thresholds, not the boxy rule's tighter
/// one).
fn face_is_off(set: &HanSet, name: &str) -> bool {
    let (Some(m), true) = (set.get(name), set.judges()) else {
        return false;
    };
    let (want_w, want_h) = set.expected_face(m);
    let over = (m.face_width - want_w).max(m.face_height - want_h);
    let under = (want_w - m.face_width).min(want_h - m.face_height);
    over > FACE_OVER || under > FACE_UNDER
}

/// `glyph` with its drawing moved by `drawn` (an affine in the drawn,
/// slanted space). This moves its outline when it is baked, and otherwise
/// its strokes (kept upright), its parts and its shapes. `None` when a shape
/// cannot take the scale (a circle stays a circle), so the caller moves it
/// without scaling.
fn transformed(font: &Font, glyph: &Glyph, drawn: Affine) -> Result<Option<Glyph>> {
    let mut g = glyph.clone();
    if g.baked {
        for contour in &mut g.outline {
            contour.path = SvgPath::from_bezpath(&(drawn * contour.path.to_bezpath()?));
        }
        return Ok(Some(g));
    }
    let slant = font.metrics.slant_of(glyph);
    let upright = slant.inverse() * drawn * slant;
    let [a, b, c, d, dx, dy] = upright.as_coeffs();
    let moves_only =
        (a - 1.0).abs() < 1e-12 && b.abs() < 1e-12 && c.abs() < 1e-12 && (d - 1.0).abs() < 1e-12;
    if !g.shapes.is_empty() && !moves_only {
        return Ok(None);
    }
    for stroke in &mut g.strokes {
        stroke.skeleton = SvgPath::from_bezpath(&(upright * stroke.skeleton.to_bezpath()?));
    }
    for component in &mut g.components {
        component.transform = (drawn * component.affine()).as_coeffs();
    }
    for shape in &mut g.shapes {
        shape.shift_x(dx);
        shift_y(shape, dy);
    }
    Ok(Some(g))
}

fn shift_y(shape: &mut crate::model::Shape, dy: f64) {
    use crate::model::Shape as S;
    match shape {
        S::Circle { cy, .. }
        | S::Ellipse { cy, .. }
        | S::Arc { cy, .. }
        | S::Drop { cy, .. }
        | S::Flame { cy, .. }
        | S::Rectangle { cy, .. } => *cy += dy,
        S::Polygon { points } => {
            for p in points {
                p[1] += dy;
            }
        }
    }
}

/// The scale and move that set `glyph`'s face to the set's size and to its
/// place in `cell`, in the drawn space, with the skeleton's scale per axis.
/// `None` when its face is the set's size already. A stroke's ink reaches
/// half a pen past its skeleton and does not scale with it. So the skeleton
/// is scaled by the amount that the face minus the pen needs.
///
/// The scale (about the centre of the face) and the centring move are
/// returned separately. So a boxy part can take the scale alone, while the
/// characters that place it are compensated by its inverse.
fn scaled_move(
    font: &Font,
    set: &HanSet,
    glyph: &Glyph,
    ink: &Ink,
    cell: Rect,
    em: f64,
) -> Option<(Affine, Vec2, [f64; 2])> {
    let [kx, ky] = face_scale(set, &glyph.name);
    if kx == 1.0 && ky == 1.0 {
        return None;
    }
    let pen = if glyph.baked {
        0.0
    } else {
        font.pen_of(glyph).width
    };
    let skeleton = |k: f64, size: f64| {
        if (k - 1.0).abs() < 1e-9 {
            1.0
        } else {
            ((k * size - pen) / (size - pen).max(1.0)).max(0.1)
        }
    };
    let (sx, sy) = (
        skeleton(kx, ink.face.width()),
        skeleton(ky, ink.face.height()),
    );
    let centre = ink.face.center().to_vec2();
    let scale =
        Affine::translate(centre) * Affine::scale_non_uniform(sx, sy) * Affine::translate(-centre);
    let scaled = Ink {
        face: Rect::from_center_size(
            ink.face.center(),
            (
                (ink.face.width() - pen) * sx + pen,
                (ink.face.height() - pen) * sy + pen,
            ),
        ),
        gravity: scale * ink.gravity,
    };
    let by = held_move(cell, scaled.face, wanted_centre(cell, &scaled, em));
    Some((scale, by, [sx, sy]))
}

/// How many cracks the glyph's ink shows. A crack is two parts within a
/// crack's width of each other, as `font review` reads `self_crowding`.
fn crowded(font: &Font, glyph: &Glyph) -> Result<usize> {
    let pen = font.pen_of(glyph).width;
    Ok(
        crate::outline_checks::findings(font, glyph, pen, &[], true)?
            .iter()
            .filter(|f| f.code == "self_crowding")
            .count(),
    )
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn share(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Every component that places `part` is placed again with the inverse of
/// `scale` (a scale about the centre of the part's face). So the ink of each
/// glyph that uses the part is exactly as it was: the part looks smaller
/// only where it stands alone. Returns the glyphs whose components were
/// compensated.
fn compensate_users(probe: &mut Font, part: &str, scale: Affine) -> Result<Vec<String>> {
    let inverse = scale.inverse();
    let users: Vec<String> = probe
        .glyphs
        .iter()
        .filter(|(_, g)| g.components.iter().any(|c| c.base == part))
        .map(|(name, _)| name.clone())
        .collect();
    for user in &users {
        {
            let glyph = probe.glyph_mut(user)?;
            for component in &mut glyph.components {
                if component.base == part {
                    component.transform = (component.affine() * inverse).as_coeffs();
                }
            }
        }
        crate::ops::reexpand(probe, user)?;
    }
    Ok(users)
}

/// The glyph with its parts spaced apart to open a crowded centre (中宫).
/// `None` when its centre is open enough, or when it has fewer than two
/// parts to space. Each component moves in the drawn space, and the glyph's
/// own strokes move as one part in the upright space. They move away from
/// the centre of the face, along the axis that the parts spread on.
fn spacing_move(
    font: &Font,
    probe: &Font,
    glyph: &Glyph,
    m: &crate::han_evenness::HanGlyphMeasure,
    set: &HanSet,
    ink: &Ink,
    em: f64,
) -> Result<Option<Glyph>> {
    if set.inner_space <= 0.0
        || m.inner_space >= set.inner_space * INNER_CLOSED
        || !spaceable(glyph)
    {
        return Ok(None);
    }
    // The parts: each component's placed ink, then the glyph's own strokes
    // as one part.
    let mut parts: Vec<(Option<usize>, Rect)> = Vec::new();
    for (i, component) in glyph.components.iter().enumerate() {
        let base = probe.glyph(&component.base)?;
        let path = outline_path(base)?;
        let bbox = component.affine().transform_rect_bbox(path.bounding_box());
        if bbox.width() > 0.0 && bbox.height() > 0.0 {
            parts.push((Some(i), bbox));
        }
    }
    if !glyph.strokes.is_empty() {
        let mut bbox: Option<Rect> = None;
        for stroke in &glyph.strokes {
            let b = stroke.skeleton.to_bezpath()?.bounding_box();
            bbox = Some(bbox.map_or(b, |u| u.union(b)));
        }
        if let Some(b) = bbox {
            let pen = font.pen_of(glyph).width;
            parts.push((None, b.inflate(pen / 2.0, pen / 2.0)));
        }
    }
    if parts.len() < 2 {
        return Ok(None);
    }
    let face = ink.face.center();
    // The axis that the parts spread along: side by side, or stacked.
    let across = parts
        .iter()
        .map(|(_, b)| (b.center().x - face.x).abs())
        .fold(0.0, f64::max)
        >= parts
            .iter()
            .map(|(_, b)| (b.center().y - face.y).abs())
            .fold(0.0, f64::max);
    let most = parts
        .iter()
        .map(|(_, b)| {
            if across {
                (b.center().x - face.x).abs()
            } else {
                (b.center().y - face.y).abs()
            }
        })
        .fold(0.0, f64::max);
    if most <= 0.0 {
        return Ok(None);
    }
    // The white that the centre lacks, read off the central ninth of the
    // face. Opening the gap by `d` adds about `3d / face_width` of white.
    let closed_by = set.inner_space - m.inner_space;
    let d = (closed_by * ink.face.width() / 3.0).clamp(0.0, SLACK * em);
    if d < LEAST_MOVE * em {
        return Ok(None);
    }
    let mut spaced = glyph.clone();
    for (part, bbox) in &parts {
        let off = if across {
            bbox.center().x - face.x
        } else {
            bbox.center().y - face.y
        };
        let step = off / most * d / 2.0;
        if step.abs() < 0.5 {
            continue;
        }
        let (dx, dy) = if across { (step, 0.0) } else { (0.0, step) };
        match part {
            Some(i) => {
                spaced.components[*i].transform =
                    (Affine::translate((dx, dy)) * spaced.components[*i].affine()).as_coeffs();
            }
            None => {
                for stroke in &mut spaced.strokes {
                    stroke.skeleton = SvgPath::from_bezpath(
                        &(Affine::translate((dx, dy)) * stroke.skeleton.to_bezpath()?),
                    );
                }
            }
        }
    }
    Ok(Some(spaced))
}

/// Balance the font's ideographs. Where the `face_off` rule finds a face
/// off, the face is scaled to the set's size. Each face is moved to where
/// it should sit in its cell (centred, pulled against its weight). The work
/// runs on a copy, measuring and moving again until nothing moves by
/// [`LEAST_MOVE`], and returns the result as one op. `only` limits it to
/// those glyphs. Run again, it changes nothing.
pub fn balance(font: &Font, only: Option<&[String]>) -> Result<BalanceChange> {
    balance_until(font, only, &|| false, &|_, _| {})
        .map(|change| change.unwrap_or_else(|| unreachable!("never called off")))
}

/// [`balance`] for a window. `told` receives how many characters, out of
/// how many, it has set in the current round. The work checks `called_off`
/// before each character. Once that returns true, the work returns `None`
/// and leaves the font as it was.
pub fn balance_until(
    font: &Font,
    only: Option<&[String]>,
    called_off: &dyn Fn() -> bool,
    told: &dyn Fn(usize, usize),
) -> Result<Option<BalanceChange>> {
    let set = HanSet::of(font)?;
    if set.glyphs.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font has no drawn ideographs to balance",
        )
        .with_hint(
            "`font balance` sets each Han character in its em cell; `font new --template cjk-basic` starts a Han set.",
        ));
    }
    // A character stands for its glyph: 海 for uni6D77.
    let named: Option<Vec<String>> = only.map(|only| {
        only.iter()
            .map(|n| {
                let mut chars = n.chars();
                match (chars.next(), chars.next(), font.glyphs.contains_key(n)) {
                    (Some(c), None, false) => crate::han_structure::glyph_for_char(font, c)
                        .map_or_else(|| n.clone(), |g| g.name.clone()),
                    _ => n.clone(),
                }
            })
            .collect()
    });
    let only = named.as_deref();
    if let Some(only) = only {
        for name in only {
            if set.get(name).is_none() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("`{name}` is not a drawn ideograph of the font"),
                )
                .with_detail("glyph", name.as_str())
                .with_hint(
                    "Name a Han character's glyph (uni6D77) or the character itself (海).",
                ));
            }
        }
    }
    let em = f64::from(font.metrics.upm);
    let parts = parts_in_use(font);
    let mut left = Vec::new();
    let mut movable = Vec::new();
    for m in &set.glyphs {
        if only.is_some_and(|o| !o.iter().any(|n| n == &m.glyph)) {
            continue;
        }
        let g = font.glyph(&m.glyph)?;
        // A named character is set by the rule, whatever it is. In the whole
        // set, only the full characters of the common blocks are set.
        let why = if only.is_some() || (full_character(m) && common(g)) {
            match left_why(g, &parts) {
                // A boxy part looks larger than its open neighbours when it
                // stands alone, so it is drawn smaller. Every character that
                // places it keeps its ink (the inverse scale compensates its
                // component). So the part is balanced for scale alone, and
                // never moved.
                Some(PART_WHY) if m.boxy => None,
                why => why,
            }
        } else if !full_character(m) {
            Some(FULL_ONLY)
        } else {
            Some(RARE_PART)
        };
        match why {
            Some(why) => left.push(LeftAlone {
                glyph: m.glyph.clone(),
                why: why.into(),
            }),
            None => movable.push(m.glyph.clone()),
        }
    }
    let off_count = |font: &Font| -> Result<usize> {
        let mut n = 0;
        for name in &movable {
            // A part is scaled but never moved, so it is not counted as off
            // its place (the review does not name it there either).
            if parts.contains(name.as_str()) {
                continue;
            }
            if let Some(off) = off_by(font, font.glyph(name)?)?
                && (off.x.abs() > OFF_CENTRE * em || off.y.abs() > OFF_CENTRE * em)
            {
                n += 1;
            }
        }
        Ok(n)
    };
    let face_off_count = |set: &HanSet| movable.iter().filter(|n| face_is_off(set, n)).count();
    let off_centre_before = off_count(font)?;
    let face_off_before = face_off_count(&set);

    let mut probe = font.clone();
    let mut probe_set = set.clone();
    let mut passes = 0;
    let mut scaled: std::collections::BTreeMap<String, [f64; 2]> = Default::default();
    let mut held: BTreeSet<String> = BTreeSet::new();
    let mut compensated: BTreeSet<String> = BTreeSet::new();
    loop {
        passes += 1;
        let mut changed = false;
        told(0, movable.len());
        for (done, name) in movable.iter().enumerate() {
            if called_off() {
                return Ok(None);
            }
            told(done, movable.len());
            // The glyph as it would be drawn now: a part of it may have taken
            // a new share earlier in this pass, and the saved drawing may be
            // older still. Measured against a stale drawing, the veto below
            // charged the move with a crack that the part had already opened,
            // and a dry run from the saved drawings disagreed with the run.
            crate::ops::reexpand(&mut probe, name)?;
            let g = probe.glyph(name)?;
            let Some(ink) = ink_of(g)? else {
                continue;
            };
            let cell = cell(&probe, g);
            let original = g.clone();
            let is_part = parts.contains(name.as_str());
            // Scale first, where the face needs it. A face whose scale would
            // bring two of its parts within a crack of each other keeps its
            // size, is only moved, and is named as held. A boxy part takes
            // the scale alone (moving it would move it in each character
            // built from it). Those characters are compensated by the inverse
            // scale, so their ink does not change.
            let scale = if held.contains(name) {
                None
            } else {
                scaled_move(&probe, &probe_set, g, &ink, cell, em)
            };
            if let Some((scale, by, k)) = scale {
                let drawn = if is_part {
                    scale
                } else {
                    Affine::translate(Vec2::new(by.x.round(), by.y.round())) * scale
                };
                let crowded_before = crowded(&probe, g)?;
                if let Some(moved) = transformed(&probe, g, drawn)? {
                    probe.insert_glyph(moved);
                    crate::ops::reexpand(&mut probe, name)?;
                    if crowded(&probe, probe.glyph(name)?)? <= crowded_before {
                        if is_part {
                            compensated.extend(compensate_users(&mut probe, name, scale)?);
                        }
                        let s = scaled.entry(name.clone()).or_insert([1.0, 1.0]);
                        *s = [s[0] * k[0], s[1] * k[1]];
                        changed = true;
                        continue;
                    }
                    probe.insert_glyph(original.clone());
                    crate::ops::reexpand(&mut probe, name)?;
                }
                held.insert(name.clone());
            }
            // A part is only scaled, never moved: its place in each character
            // built from it belongs to that character's drawing.
            if !is_part {
                let by = held_move(cell, ink.face, wanted_centre(cell, &ink, em));
                if by.x.abs() >= LEAST_MOVE * em || by.y.abs() >= LEAST_MOVE * em {
                    // Whole units, like everything that the font draws.
                    let by = Vec2::new(by.x.round(), by.y.round());
                    if let Some(moved) = transformed(&probe, &original, Affine::translate(by))? {
                        probe.insert_glyph(moved);
                        crate::ops::reexpand(&mut probe, name)?;
                        changed = true;
                        continue;
                    }
                }
            }
            // A centre that is crowded where the set's is open is spaced
            // apart (its parts, not its whole face), when it has parts to
            // space. A part is not spaced: spread in place, it would change
            // in every character built from it, and nothing would correct
            // those characters.
            if !is_part
                && spaceable(probe.glyph(name)?)
                && let Some(m) = probe_set.get(name)
                && m.inner_space < probe_set.inner_space * INNER_CLOSED
                && let Some(spaced) =
                    spacing_move(&probe, &probe, probe.glyph(name)?, m, &probe_set, &ink, em)?
            {
                let crowded_before = crowded(&probe, probe.glyph(name)?)?;
                probe.insert_glyph(spaced);
                crate::ops::reexpand(&mut probe, name)?;
                if crowded(&probe, probe.glyph(name)?)? <= crowded_before {
                    changed = true;
                    continue;
                }
                probe.insert_glyph(original.clone());
                crate::ops::reexpand(&mut probe, name)?;
            }
        }
        probe_set = HanSet::of(&probe)?;
        if !changed || passes >= PASSES {
            break;
        }
    }

    let mut balanced = Vec::new();
    let mut ops = Vec::new();
    let changed_names: BTreeSet<&String> = movable.iter().chain(compensated.iter()).collect();
    for name in changed_names {
        let (was, now) = (font.glyph(name)?, probe.glyph(name)?);
        if was.strokes == now.strokes
            && was.components == now.components
            && was.shapes == now.shapes
            && (!was.baked || was.outline == now.outline)
        {
            continue;
        }
        if was.baked {
            ops.push(Op::SetOutline {
                glyph: name.clone(),
                outline: now.outline.clone(),
            });
            continue;
        }
        if was.strokes != now.strokes {
            ops.push(Op::SetStrokes {
                glyph: name.clone(),
                strokes: now.strokes.clone(),
            });
        }
        if was.components != now.components {
            ops.push(Op::SetComponents {
                glyph: name.clone(),
                components: now.components.clone(),
            });
        }
        if was.shapes != now.shapes {
            ops.push(Op::SetShapes {
                glyph: name.clone(),
                shapes: now.shapes.clone(),
            });
        }
        // Only a glyph that the balance set itself gets a `Balanced` row. A
        // compensated glyph keeps its ink unchanged; only its component moved.
        if !movable.iter().any(|n| n == name) {
            continue;
        }
        let (Some(before), Some(after)) = (ink_of(was)?, ink_of(now)?) else {
            continue;
        };
        let off = |font: &Font, g: &Glyph| -> Result<[f64; 2]> {
            Ok(off_by(font, g)?.map_or([0.0, 0.0], |v| [round2(v.x), round2(v.y)]))
        };
        let moved = after.face.center() - before.face.center();
        balanced.push(Balanced {
            glyph: name.clone(),
            ch: was.unicodes.first().copied(),
            moved: [round2(moved.x), round2(moved.y)],
            scaled: scaled
                .get(name)
                .map_or([1.0, 1.0], |s| [share(s[0]), share(s[1])]),
            face_before: [
                share(before.face.width() / em),
                share(before.face.height() / em),
            ],
            face_after: [
                share(after.face.width() / em),
                share(after.face.height() / em),
            ],
            off_before: off(font, was)?,
            off_after: off(&probe, now)?,
        });
    }
    let n = balanced.len();
    Ok(Some(BalanceChange {
        measured: set.glyphs.len(),
        balanced,
        left,
        off_centre_before,
        off_centre_after: off_count(&probe)?,
        face_off_before,
        face_off_after: face_off_count(&probe_set),
        held: held
            .into_iter()
            .map(|glyph| LeftAlone {
                glyph,
                why: "its face is off the set's, but scaled two of its parts come within a crack of each other: moved only, its drawing must change".into(),
            })
            .collect(),
        passes,
        op: (!ops.is_empty()).then(|| Op::Batch {
            label: Some(format!("balance {n} ideographs")),
            ops,
        }),
    }))
}

/// What `font review` reports about where an ideograph sits in its cell: a
/// face that is off where its weight puts it by more than [`OFF_CENTRE`] of
/// the em, with the move that corrects it. `parts` holds the glyphs that
/// other glyphs place as parts ([`parts_in_use`]). The review reads them
/// once for every glyph that it reviews.
pub(crate) fn findings(
    font: &Font,
    glyph: &Glyph,
    set: &HanSet,
    parts: &BTreeSet<&str>,
) -> Result<Vec<Finding>> {
    if !set.get(&glyph.name).is_some_and(full_character) || !common(glyph) {
        return Ok(Vec::new());
    }
    // Only what `font balance` would move, so that the suggested fix works.
    if left_why(glyph, parts).is_some() {
        return Ok(Vec::new());
    }
    let Some(off) = off_by(font, glyph)? else {
        return Ok(Vec::new());
    };
    let em = f64::from(font.metrics.upm);
    if off.x.abs() <= OFF_CENTRE * em && off.y.abs() <= OFF_CENTRE * em {
        return Ok(Vec::new());
    }
    let words = |v: f64, plus: &str, minus: &str| {
        if v.abs() < 0.5 {
            None
        } else {
            Some(format!(
                "{} units {}",
                v.abs().round(),
                if v > 0.0 { plus } else { minus }
            ))
        }
    };
    // The face is `off` away from its place: it should move by `off`.
    let moves: Vec<String> = [words(off.x, "right", "left"), words(off.y, "up", "down")]
        .into_iter()
        .flatten()
        .collect();
    let name = &glyph.name;
    Ok(vec![Finding {
        code: "off_centre".into(),
        severity: Severity::Low,
        message: format!(
            "its face sits off the middle of its cell for its weight: it belongs {} of where it is (centred, pulled a quarter of the way against its centre of gravity)",
            moves.join(" and ")
        ),
        fix: format!("font balance {name} (or font balance: the whole set at once)"),
    }])
}

// Why not the CLI or the UI: the tests check the centre of gravity of an outline with a
// hole, and the pull against the weight, on shapes drawn here. The CLI shows them only
// through the moves that `font balance` makes.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_centre_of_gravity_counts_a_hole_against_the_ink() {
        // A 100 × 100 square with a 50 × 50 hole in its right half.
        let path = BezPath::from_svg(
            "M 0 0 L 100 0 L 100 100 L 0 100 Z M 50 25 L 50 75 L 100 75 L 100 25 Z",
        )
        .unwrap();
        let g = centre_of_gravity(&path).unwrap();
        // Ink 10000 at 50 minus 2500 at 75: (500000 - 187500) / 7500.
        assert!((g.x - 41.667).abs() < 0.01, "{g:?}");
        assert!((g.y - 50.0).abs() < 0.01, "{g:?}");
    }

    #[test]
    fn a_face_heavy_at_the_top_sits_a_little_low_within_the_slack() {
        let cell = Rect::new(0.0, -120.0, 1000.0, 880.0);
        let ink = Ink {
            face: Rect::new(100.0, -50.0, 900.0, 750.0),
            gravity: Point::new(500.0, 500.0),
        };
        let want = wanted_centre(cell, &ink, 1000.0);
        // Heavy by 150 at the top: pulled down a quarter of that, limited to
        // the slack of 30.
        assert_eq!(want, Point::new(500.0, 380.0 - 30.0));
        let by = held_move(cell, ink.face, want);
        // The face's centre is at 350 already, so the move is zero.
        assert_eq!(by, Vec2::new(0.0, 0.0));
    }

    #[test]
    fn a_scaled_boxy_part_keeps_every_users_ink() {
        use crate::model::{Component, GlyphStatus, Metrics, Stroke, StrokeRole};
        let mut font = Font::new("Han", "Regular", Metrics::default());
        let mut part = Glyph::new("uni53E3", vec!['口'], 1000.0);
        part.strokes = vec![
            Stroke {
                flourish: None,
                id: "left".into(),
                role: StrokeRole::Shu,
                skeleton: SvgPath("M 90 910 L 90 90".into()),
                start: None,
                end: None,
                width: Default::default(),
            },
            Stroke {
                flourish: None,
                id: "top".into(),
                role: StrokeRole::Heng,
                skeleton: SvgPath("M 90 910 L 910 910".into()),
                start: None,
                end: None,
                width: Default::default(),
            },
            Stroke {
                flourish: None,
                id: "right".into(),
                role: StrokeRole::Shu,
                skeleton: SvgPath("M 910 910 L 910 90".into()),
                start: None,
                end: None,
                width: Default::default(),
            },
            Stroke {
                flourish: None,
                id: "bottom".into(),
                role: StrokeRole::Heng,
                skeleton: SvgPath("M 90 90 L 910 90".into()),
                start: None,
                end: None,
                width: Default::default(),
            },
        ];
        part.status = GlyphStatus::Designed;
        font.insert_glyph(part);
        let mut user = Glyph::new("uni54C1", vec!['品'], 1000.0);
        user.components = vec![Component {
            base: "uni53E3".into(),
            transform: [0.5, 0.0, 0.0, 0.5, 100.0, 100.0],
        }];
        user.status = GlyphStatus::Designed;
        font.insert_glyph(user);
        crate::ops::reexpand(&mut font, "uni53E3").unwrap();
        crate::ops::reexpand(&mut font, "uni54C1").unwrap();
        let before = outline_path(font.glyph("uni54C1").unwrap())
            .unwrap()
            .bounding_box();

        let ink = ink_of(font.glyph("uni53E3").unwrap()).unwrap().unwrap();
        let centre = ink.face.center().to_vec2();
        let scale = Affine::translate(centre) * Affine::scale(0.94) * Affine::translate(-centre);
        let scaled = transformed(&font, font.glyph("uni53E3").unwrap(), scale)
            .unwrap()
            .unwrap();
        font.insert_glyph(scaled);
        crate::ops::reexpand(&mut font, "uni53E3").unwrap();
        compensate_users(&mut font, "uni53E3", scale).unwrap();
        let after = outline_path(font.glyph("uni54C1").unwrap())
            .unwrap()
            .bounding_box();

        // The part looks smaller alone, and the ink of the glyph that uses it
        // did not move. That ink moves at most by the pen width that the part
        // lost. A part scaled by `s` is now drawn at `s^0.6` of the pen (see
        // `parts::part_pen_share`). So a six per cent scaling thins it by
        // four, and the ink shifts by under a unit. `compensate_users` keeps
        // the placement itself.
        assert!(
            (before.x0 - after.x0).abs() < 1.5,
            "{before:?} -> {after:?}"
        );
        assert!(
            (before.y0 - after.y0).abs() < 1.5,
            "{before:?} -> {after:?}"
        );
        assert!(
            (before.width() - after.width()).abs() < 3.0,
            "{before:?} -> {after:?}"
        );
        assert!(
            (before.height() - after.height()).abs() < 3.0,
            "{before:?} -> {after:?}"
        );
    }
}
