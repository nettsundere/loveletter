//! Spacing and kerning read off the shapes. One rule covers the whole font
//! (how much white a straight stem gets), and each glyph gets spacing from
//! its own profile. Round sides and open diagonals recede, so they get less.
//!
//! The white beside a glyph is measured as an area between its outline and
//! the edge of its box, over the zone that the glyph occupies. This is how a
//! designer squints at the space between letters, rather than at the
//! extremes.

use kurbo::{BezPath, Shape};

use crate::Result;
use crate::layout::{KERN_GROUP_LEFT, KERN_GROUP_RIGHT, layout_text};
use crate::measure::ink_runs_at_y;
use crate::model::{Font, Glyph, Voice};
use crate::ops::Op;
use crate::private_use_scripts::{PrivateUseRole, is_letter, private_use_char};

/// How the white beside a glyph is measured.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpacingRule {
    /// The sidebearing a straight stem gets, as a fraction of the pen width.
    pub tightness: f64,
    /// How deep into a shape the white counts, as a fraction of the pen
    /// width. Past this depth, the counter belongs to the glyph's design.
    pub depth: f64,
    /// How much of a side's own white is taken off its sidebearing. A shape
    /// that recedes gets less white, but only by part of the amount that it
    /// recedes. So an open side still looks like an edge.
    pub recede: f64,
}

impl Default for SpacingRule {
    fn default() -> Self {
        SpacingRule {
            tightness: 0.6,
            depth: 1.0,
            recede: 0.5,
        }
    }
}

pub(crate) fn outline(glyph: &Glyph) -> Result<BezPath> {
    let mut all = BezPath::new();
    for c in &glyph.outline {
        all.extend(c.path.to_bezpath()?);
    }
    Ok(all)
}

/// The least sidebearing of a bracket, in pens.
const FENCE_FLOOR: f64 = 0.5;

/// The zone that a glyph is spaced in: baseline to x-height, or to cap
/// height.
fn zone(font: &Font, top: f64) -> (f64, f64) {
    let m = &font.metrics;
    if top <= m.x_height + font.style.rules.overshoot + 1.0 {
        (0.0, m.x_height)
    } else {
        (0.0, m.cap_height)
    }
}

/// The zone that a glyph is spaced and kerned in. A lowercase letter is
/// measured on its x-height body, however far its ascender, dot or tail
/// reach. Any other glyph is measured by its height.
fn zone_of(font: &Font, glyph: &Glyph, top: f64) -> (f64, f64) {
    if glyph.unicodes.iter().any(|c| c.is_lowercase()) {
        (0.0, font.metrics.x_height)
    } else {
        zone(font, top)
    }
}

/// How a glyph's sides measure for spacing: the mean white on each side
/// over its zone, capped at `depth`, measured from the outermost ink *in
/// the zone*; and where that ink sits against the box. `None` without an
/// outline.
struct SideWhites {
    /// `(left, right)` mean white.
    white: (f64, f64),
    /// How far the outermost ink in the zone sits in from the box edge: the
    /// distance that a tail, a hook or a foot outside the zone reaches past
    /// it.
    overhang: (f64, f64),
    /// Read over its own height (a bracket, see [`side_reading_in`]).
    fence: bool,
}

fn side_reading(font: &Font, glyph: &Glyph, rule: &SpacingRule) -> Result<Option<SideWhites>> {
    side_reading_in(font, glyph, rule, None)
}

/// [`side_reading`] over `zone` (bottom, top) where one is given, and
/// otherwise over the zone that the glyph is spaced in ([`zone_of`]).
fn side_reading_in(
    font: &Font,
    glyph: &Glyph,
    rule: &SpacingRule,
    zone: Option<(f64, f64)>,
) -> Result<Option<SideWhites>> {
    let path = outline(glyph)?;
    if path.elements().is_empty() {
        return Ok(None);
    }
    let bbox = path.bounding_box();
    let pen = font.pen_of(glyph).width;
    let depth = pen * rule.depth;
    let mut fence = false;
    let (bottom, top) = zone.unwrap_or_else(|| {
        let (bottom, top) = zone_of(font, glyph, bbox.y1);
        // A bracket's arms reach past the zone above and below. They are not
        // a hook or a tail that hangs over the next glyph, but the bracket's
        // own height, which is spaced whole (`[]` closed into a box).
        fence = !glyph.unicodes.is_empty()
            && !glyph.unicodes.iter().any(|c| c.is_alphabetic())
            && bbox.y0 < bottom - pen
            && bbox.y1 > top;
        if fence {
            (bbox.y0, bbox.y1)
        } else {
            (bottom, top)
        }
    });
    // One scan through the middle of each of 40 equal bands of the zone,
    // never on its lines. A scan exactly on the baseline or the cap height
    // runs along a flat foot or top, where the ink is an edge of no height.
    // One such row would set the outermost ink on its own. (And the top line
    // counts no ink where the bottom line counts all of it.)
    let steps = 40;
    let lines: Vec<Option<(f64, f64)>> = (0..steps)
        .map(|i| {
            let y = bottom + (top - bottom) * (i as f64 + 0.5) / steps as f64;
            let runs = ink_runs_at_y(&path, y);
            Some((runs.first()?.0, runs.last()?.1))
        })
        .collect();
    // The edges that the eye uses for spacing: the outermost ink in the
    // zone. A tail below it (j) or a hook above it (f) does not count; these
    // hang out as they do in every shipping font.
    let (edge_left, edge_right) = lines
        .iter()
        .flatten()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, r), (a, b)| {
            (l.min(*a), r.max(*b))
        });
    if !edge_left.is_finite() {
        // No ink in the zone at all (an underscore below it): the box is
        // the only thing to space by, with every line open.
        return Ok(Some(SideWhites {
            white: (depth, depth),
            overhang: (0.0, 0.0),
            fence,
        }));
    }
    let (mut left, mut right) = (0.0, 0.0);
    for line in &lines {
        match line {
            Some((first, last)) => {
                left += (first - edge_left).min(depth);
                right += (edge_right - last).min(depth);
            }
            None => {
                left += depth;
                right += depth;
            }
        }
    }
    let n = lines.len() as f64;
    Ok(Some(SideWhites {
        white: (left / n, right / n),
        overhang: (edge_left - bbox.x0, bbox.x1 - edge_right),
        fence,
    }))
}

/// Where a glyph's body starts and ends: the outermost ink in its spacing
/// zone, `(left, right)` in font units. A tail below (j) or a hook above
/// (f) may reach past these. The body is the part that sits in the advance.
pub(crate) fn body_edges(font: &Font, glyph: &Glyph) -> Result<Option<(f64, f64)>> {
    let path = outline(glyph)?;
    if path.elements().is_empty() {
        return Ok(None);
    }
    let b = path.bounding_box();
    Ok(side_reading(font, glyph, &SpacingRule::default())?
        .map(|s| (b.x0 + s.overhang.0, b.x1 - s.overhang.1)))
}

/// Mean white on each side of the outline over the zone, in font units:
/// how far the ink sits back from the outermost ink in the zone, capped at
/// `depth`. `(left, right)`; `None` when the glyph has no outline.
pub fn side_whites(font: &Font, glyph: &Glyph, rule: &SpacingRule) -> Result<Option<(f64, f64)>> {
    Ok(side_reading(font, glyph, rule)?.map(|s| s.white))
}

/// What spacing a set of glyphs by one rule changes:
/// - the ops;
/// - each glyph's new sides;
/// - the placeholders left as the template drew them;
/// - how many glyphs stand on the em instead (ideographs and the marks of
///   Han text, see [`crate::line_setting`]).
#[derive(Debug, Clone, Default)]
pub struct Spaced {
    pub ops: Vec<Op>,
    pub spaced: Vec<(String, f64, f64)>,
    pub placeholders_left: usize,
    pub full_width: usize,
}

/// Space `names` (every glyph when `None`) by `run`, the way `font space`
/// does. Spacing the whole font also stores the run on the font
/// ([`Op::SetSpacing`]). So a rebuild spaces the redrawn letters again by
/// it, and the review measures their white against it.
pub fn space_font(
    font: &Font,
    run: crate::model::SpacingRun,
    names: Option<&[String]>,
) -> Result<Spaced> {
    run.validate()?;
    let rule = SpacingRule {
        tightness: run.tightness,
        ..Default::default()
    };
    let chosen: Vec<&Glyph> = match names {
        Some(names) => names.iter().map(|n| font.glyph(n)).collect::<Result<_>>()?,
        None => font.ordered_glyphs().collect(),
    };
    // Parts first: a part spaced after a glyph built from it would move
    // that glyph's ink a second time.
    let chosen = crate::parts::parts_first(font, chosen);
    let mut out = Spaced::default();
    for g in chosen {
        if let Some((left, right)) = sidebearings_for(font, g, &rule)? {
            // A placeholder never changes: until it is derived or drawn, it
            // is the template's drawing, not the font's.
            if g.status == crate::model::GlyphStatus::Placeholder {
                out.placeholders_left += 1;
                continue;
            }
            let full_width = font.full_width(g);
            out.full_width += usize::from(full_width);
            out.spaced.push((g.name.clone(), left, right));
            // A composed character is laid out in the face of its own em, so
            // it is put back on the em by its advance alone. Its parts may
            // move earlier in the run, and sides worked out before the run
            // would then miss the em; the composer places the parts as they
            // stand when the op applies.
            let em = f64::from(font.metrics.upm);
            if full_width
                && g.structure.is_some()
                && font.monospace.is_none()
                && (g.advance - em).abs() >= 0.5
            {
                out.ops.push(Op::SetAdvance {
                    glyph: g.name.clone(),
                    advance: em,
                });
                continue;
            }
            // Ink that hangs far outside its zone (a slanted tail, a swash)
            // can ask for sides that add up to a width below zero. The glyph
            // then takes no room, and its right side gives up the rest.
            let right = match g.sidebearings()? {
                Some((now_left, now_right)) => {
                    let width = g.advance + (left - now_left) + (right - now_right);
                    if width < 0.0 {
                        (right - width).ceil()
                    } else {
                        right
                    }
                }
                None => right,
            };
            if let Some(last) = out.spaced.last_mut() {
                last.2 = right;
            }
            out.ops.push(Op::SetSidebearings {
                glyph: g.name.clone(),
                left: Some(left),
                right: Some(right),
            });
        }
    }
    if names.is_none() && !out.ops.is_empty() && font.spacing != Some(run) {
        out.ops.push(Op::SetSpacing { run: Some(run) });
    }
    Ok(out)
}

/// The rule that the font's glyphs are measured against: the one that the
/// whole font was last spaced by, and otherwise the default.
pub fn font_rule(font: &Font) -> SpacingRule {
    font.spacing
        .map_or_else(SpacingRule::default, |run| SpacingRule {
            tightness: run.tightness,
            ..Default::default()
        })
}

/// The sidebearings that the rule gives this glyph, as box sidebearings.
/// They are the target white for a straight stem, minus the white that the
/// shape already has, measured to the outermost ink in its zone. A tail or
/// hook outside the zone hangs past that, so its box sidebearing can go
/// below the floor, even negative. A full-width glyph (an ideograph, a mark
/// of Han text) is not spaced by its shape: it stands on the em (see
/// [`em_sidebearings`]).
pub fn sidebearings_for(
    font: &Font,
    glyph: &Glyph,
    rule: &SpacingRule,
) -> Result<Option<(f64, f64)>> {
    // A flourish (a canopy over a capital, a longer bar) hangs over the
    // letters beside its letter and takes no room. So the letter is spaced
    // as it is without the flourish, and the sides are then counted from
    // the ink with it, which is where `glyph set-sidebearings` counts them.
    // A letter drawn to join is spaced by its body, which leaves the
    // flourish out already.
    if !crate::cursive::spaced_by_joins(font, glyph)
        && let Some(plain) = crate::flourish::plain_letter(font, glyph)?
    {
        let (Some((left, right)), Some(plain_now), Some(now)) = (
            sidebearings_for(font, &plain, rule)?,
            plain.sidebearings()?,
            glyph.sidebearings()?,
        ) else {
            return Ok(None);
        };
        return Ok(Some((
            left - (plain_now.0 - now.0),
            right - (plain_now.1 - now.1),
        )));
    }
    if font.metrics.italic_angle == 0.0 || glyph.stands_upright() {
        return sidebearings_in_frame(font, glyph, rule);
    }
    // An italic is spaced in its own slanted frame, the frame that `check`
    // and kerning read it in. The sides are found on the glyph made upright.
    // They are then applied to the drawing as the same shift and the same
    // change of advance. (A shear moves nothing sideways at the line that it
    // slants about, so the two frames differ only by where each box starts.)
    let upright = font.upright_glyph(glyph);
    let Some(wanted) = sidebearings_in_frame(font, &upright, rule)? else {
        return Ok(None);
    };
    // The sides are read as they will be applied: beside the body of a
    // letter drawn to join, and beside the ink of every other glyph. Sides
    // read beside the ink and applied beside the body left a joined `l`,
    // slanted 22 degrees, a width below zero.
    let (Some(upright_now), Some(drawn_now)) = (
        sidebearings_of(font, &upright)?,
        sidebearings_of(font, glyph)?,
    ) else {
        return Ok(Some(wanted));
    };
    Ok(Some((
        (drawn_now.0 + wanted.0 - upright_now.0).round(),
        (drawn_now.1 + wanted.1 - upright_now.1).round(),
    )))
}

/// [`sidebearings_for`] in the frame that the glyph is given in: upright for
/// an upright font, and the glyph made upright for an italic.
fn sidebearings_in_frame(
    font: &Font,
    glyph: &Glyph,
    rule: &SpacingRule,
) -> Result<Option<(f64, f64)>> {
    // A mark is drawn on its base, not on the line: it takes no room and is
    // never spaced. An accented letter is spaced as its base is, and takes
    // the base's advance whenever it is drawn (see `mark_seating`).
    // A joined form has its letter's width, with its joins reaching both
    // edges. A part (a tail that several letters share) has no room of its
    // own either: its letters place it, and spacing it would move it in
    // every one of them.
    if glyph.is_mark()
        || glyph.name.starts_with(crate::model::MARK_PREFIX)
        || font.is_part(glyph)
        || crate::cursive::JoinForm::of_glyph(glyph).is_some()
        || crate::natural_variation::is_variant(font, &glyph.name)
        || crate::mark_seating::seated_advance(font, glyph).is_some()
    {
        return Ok(None);
    }
    if font.full_width(glyph) {
        return em_sidebearings(font, glyph);
    }
    // A letter drawn to join is spaced by its body: its joins reach the
    // edges, whatever the spacing (see `sidebearings_of`).
    let body = crate::cursive::body_of(font, glyph)?;
    let glyph = body.as_ref().unwrap_or(glyph);
    let Some(side) = side_reading(font, glyph, rule)? else {
        return Ok(None);
    };
    let pen = font.pen_of(glyph).width;
    let target = pen * rule.tightness;
    // A bracket's open side is white all the way up, which would leave it
    // the floor: two of them face to face (`[]`) then nearly touch.
    let floor = pen * if side.fence { FENCE_FLOOR } else { 0.1 };
    let (left_white, right_white) = side.white;
    let (left_overhang, right_overhang) = side.overhang;
    let mut sides = (
        ((target - left_white * rule.recede).max(floor) - left_overhang).round(),
        ((target - right_white * rule.recede).max(floor) - right_overhang).round(),
    );
    // On a joining form, the joined side holds the join, not spacing. Its
    // stroke runs to the edge (and a little past it) to meet the next
    // letter's stroke. So that side keeps what it has, and only the open
    // side is spaced. A joined script is never letter-spaced.
    if let Some(shaping) = glyph.shaping.filter(|s| s.join_left || s.join_right)
        && let Some((left, right)) = glyph.sidebearings()?
    {
        if shaping.join_left {
            sides.0 = left;
        }
        if shaping.join_right {
            sides.1 = right;
        }
    }
    Ok(Some(sides))
}

/// The sidebearings that the rule gives `glyph`, read over its own ink from
/// its lowest to its highest point, with `pen` as the stem that it is
/// measured against. This is how a glyph that stands on the em (a kana, a
/// mark of Han text) would be spaced if it were set proportionally, as
/// `palt` sets it (and `vpal`, turned a quarter; see
/// [`crate::proportional`]). The result is the target white for a straight
/// stem, minus the part of the shape's own white that the rule takes off,
/// and never under the floor. `None` without ink.
pub(crate) fn proportional_sidebearings(
    font: &Font,
    glyph: &Glyph,
    rule: &SpacingRule,
    pen: f64,
) -> Result<Option<(f64, f64)>> {
    let path = outline(glyph)?;
    if path.elements().is_empty() {
        return Ok(None);
    }
    let b = path.bounding_box();
    if b.height() <= 0.0 {
        return Ok(None);
    }
    let Some(side) = side_reading_in(font, glyph, rule, Some((b.y0, b.y1)))? else {
        return Ok(None);
    };
    let target = pen * rule.tightness;
    // A bracket's open side is white all the way up, which would leave it
    // the floor: two of them face to face (`[]`) then nearly touch.
    let floor = pen * if side.fence { FENCE_FLOOR } else { 0.1 };
    let (left_white, right_white) = side.white;
    Ok(Some((
        (target - left_white * rule.recede).max(floor).round(),
        (target - right_white * rule.recede).max(floor).round(),
    )))
}

/// The white that one side of a glyph shows on each row, as the kerning
/// measure reads it ([`side_white`] under the measure's own model: through
/// its cone, open as deep as its open depth). It serves a measure that reads
/// the same white turned a quarter (see [`crate::vertical_kerning`]).
/// `edges` is the distance from the advance edge to the outermost ink, row
/// by row.
pub(crate) fn open_white(edges: &[Option<f64>], pen: f64) -> Vec<f64> {
    let m = KernModel::default();
    let outermost = edges
        .iter()
        .flatten()
        .copied()
        .fold(f64::INFINITY, f64::min);
    if !outermost.is_finite() {
        return vec![f64::INFINITY; edges.len()];
    }
    side_white(
        &m,
        edges,
        outermost,
        pen,
        m.open_depth,
        0.0,
        (0, edges.len().saturating_sub(1)),
    )
}

/// How much the eye sees of a white of `white` font units beside a pen of
/// `pen`, in the kerning measure's model ([`seen`] under its own model): all
/// of a narrow white, and less and less of a wide one.
pub(crate) fn seen_white(white: f64, pen: f64) -> f64 {
    seen(&KernModel::default(), white, pen)
}

/// The white that two flat stems spaced by the rule show between them, in
/// pens: the reference that a pair's white is measured against.
pub(crate) const FLAT_STEMS_APART: f64 = STEMS_APART;

/// The fraction of the stems' white that is the closest any kern brings a
/// pair's ink.
pub(crate) const NEAREST_SHARE: f64 = NEAREST;

/// The sidebearings that stand a full-width glyph on the em. Han text is set
/// on a grid of one advance, so every ideograph and every mark of its text
/// takes the em, whatever its shape. A glyph already on the em keeps its
/// sides: where it sits in the em box is a matter of drawing, not spacing.
/// A glyph off the em (a new glyph, or one that an alphabet's rule spaced)
/// is put back. An ideograph is centred in the em box. A mark of
/// punctuation keeps its distance from the left edge as drawn, since its
/// corner of the box is part of its design (。 sits low left in mainland
/// text, and in the middle in Taiwan's).
pub fn em_sidebearings(font: &Font, glyph: &Glyph) -> Result<Option<(f64, f64)>> {
    let Some((left, right)) = glyph.sidebearings()? else {
        return Ok(None);
    };
    let em = f64::from(font.metrics.upm);
    if (glyph.advance - em).abs() < 0.5 {
        return Ok(Some((left, right)));
    }
    let ink = glyph.advance - left - right;
    let left = if font.script_of_glyph(glyph) == Some("han") {
        ((em - ink) / 2.0).round()
    } else {
        left.clamp(0.0, (em - ink).max(0.0)).round()
    };
    Ok(Some((left, em - ink - left)))
}

/// The white beside a glyph's ink, `(left, right)`, as `glyph
/// set-sidebearings` sets it. It is the white beside the whole ink. For a
/// letter drawn to join in a joined font, it is the white beside its body;
/// the strokes that enter and leave it reach the edges, whatever the
/// spacing. `None` with no ink.
pub fn sidebearings_of(font: &Font, glyph: &Glyph) -> Result<Option<(f64, f64)>> {
    match crate::cursive::body_sidebearings(font, glyph)? {
        Some(sides) => Ok(Some(sides)),
        None => glyph.sidebearings(),
    }
}

/// The fraction of `tightness × pen` that the spacing rule leaves beside a
/// glyph, on average over this font's glyphs. Round and open shapes get less
/// than a stem, and a tail that hangs out makes a box sidebearing smaller
/// still. This value turns a sidebearing read off another font back into a
/// tightness.
pub(crate) fn rule_share(font: &Font) -> Result<Option<f64>> {
    let rule = SpacingRule::default();
    let (mut sum, mut n) = (0.0, 0usize);
    // A full-width glyph stands on the em, not on the rule.
    for g in font
        .ordered_glyphs()
        .filter(|g| !g.outline.is_empty() && !font.full_width(g))
    {
        if let Some((left, right)) = sidebearings_for(font, g, &rule)? {
            let pen = font.pen_of(g).width;
            if pen > 0.0 {
                sum += (left + right) / 2.0 / (rule.tightness * pen);
                n += 1;
            }
        }
    }
    Ok((n > 0).then(|| sum / n as f64))
}

// Kerning reads two things off a pair, and kerns by both.
//
// The white: each side of a glyph, as the white that the eye sees beside
// it. From it comes the kern that would make the pair show as much white
// as two of the font's own stems show.
//
// The slack: how much nearer the two could stand than their outermost
// points already are. For letters it is measured row by row (o under T's
// bar). For a mark of punctuation it is measured in the plane (a quote over
// a lowercase letter shares no row with it).
//
// White without slack is white that the designer chose with the
// sidebearings (K·i, T·H, N·o), and it gets no kern. With slack, the pull
// is the geometric mean of the two, and the kern is a fraction of the pull
// that depends on the kind of pair. Those fractions are a designer's policy:
// the font's voice. The defaults are the medians over shipping fonts.
//
// Every depth below is counted in the font's own rhythm, the distance
// between two of its stems, not in pens. A serif face sets its stems 1.4 to
// 2.6 pens apart, where a monoline sans sets them 1.2 apart, so measured in
// pens every side of a serif face looks open. That unit is one pen in a
// font spaced by the default rule. Where a depth below says pens, it means
// this unit. A serif makes no slack: a side that is a straight stem is read
// as that stem.
//
// The measure was tested in two ways.
//
// First, on the outlines of each of 122 shipping fonts, with the voice
// fitted to a tenth of the font's table (loveletter-compile's
// `kern_fidelity` test). Over the 66 fonts with 200 pairs or more, the
// median font has:
// - 78 % of its pairs predicted within 40 % or 25 units;
// - 77 % of its big kerns given the right sign;
// - 8 % of the pairs that it leaves alone kerned.
// (2026-10-01. Before the slack, the fractions and the font's own unit, the
// figures were 56 %, 58 % and 26 %.)
//
// Second, on the templates' shapes, against the median of what fifteen
// shipping fonts kern (the CLI's `auto_kern_matches_shipping_fonts` tests):
// 145 of 168 and 151 of 166 pairs are within tolerance on the two halves.

/// The distance in font units between the rows of the band that every
/// kerning measure reads. It is fine enough that the scan never skips a
/// serif's slab, which is a few units thick.
const ROW: f64 = 2.0;
/// The white at a line also takes in the glyph's ink on nearby lines, at
/// this many units of distance per unit of height. A dot, a tail or a bar
/// above or below a line is part of the side that the eye reads there.
const CONE: f64 = 0.5;
/// White within this many pen widths of the nearer ink counts in full...
const NEAR: f64 = 0.1;
/// ...and past it fades, by `1/e` every this many pen widths.
const FALLOFF: f64 = 0.45;
/// An open side is read at most this many pen widths past the glyph's
/// outermost ink. Where the letter has a counter of its own beside that
/// side, the reading goes further, into that counter (see
/// [`COUNTER_DEPTH`]). So a bowl's open part is read instead of being cut
/// off at a fixed cap.
const OPEN_DEPTH: f64 = 1.25;
/// How deep a side's open white is read into a letter's own counter, as a
/// fraction of the counter. A bowl's open part reaches about half as far out
/// as its loop is wide. Fitted against shipping fonts: reading the whole
/// counter (1.0) kerns bowls harder than their designers do.
const COUNTER_DEPTH: f64 = 0.5;
/// The most that a counter widens the depth cap, in pen widths. So for a
/// letter with a very wide internal white (a display face's H), the measure
/// does not read the whole neighbour through it.
const COUNTER_CAP: f64 = 3.0;
/// The near point of a pair's white (its 10th percentile over the height)
/// keeps at least this fraction of the white that two of the font's stems
/// show. A kern that would crowd the nearest rows is held back, however open
/// the pair looks above them. Fitted against shipping fonts (their kerned
/// pairs keep the near point at about three quarters of the stems' white).
const NEAR_FLOOR: f64 = 0.8;
/// The open part of a pair's white (the mean of its median-to-p75) is
/// brought to this fraction of the stems' white. 1 matches the stems. Above
/// 1, the open part stays looser than two stems, as a lab may prefer.
const OPEN_TARGET: f64 = 1.0;
/// How much less a row of white counts when it is open to the top or the
/// bottom than when it is enclosed. Open white lies under an arm or beside
/// a diagonal, where it runs to the edge of the zone with no ink closing it.
/// Enclosed white is bounded above and below by ink: a hole or a notch. 0
/// reads every row the same; 1 lets open white count for nothing. The arm
/// of Г or the bar of Т must stay long. Yet the hole under it must not count
/// as a gap that the kern then tries to close. So open white is worth less.
const OPEN_DISCOUNT: f64 = 0.1;
/// The white of a pair as an area with a depth limit. Each side is read at
/// most this many pen widths past its outermost ink. This is deeper than
/// the open cap ([`OPEN_DEPTH`]), so the open part of a pair is read whole
/// instead of cut off. (Examples are the hole under Р's bowl before П, and
/// the white under Г's arm.) Then `kern explain` can report how big it is
/// (`white_area`). A side with no ink on a row gets the limit. The limit
/// only guards against a row of nothing. It is set well past the depth of
/// any pair's open part, so the area responds to a kern wherever the eye
/// does. (With a cap of a quarter of the cap height, the owner's own
/// measurement of РП saturated, and its 75th percentile stopped moving with
/// the kern.)
const AREA_DEPTH: f64 = 3.0;
/// The weight of the depth-limited area in the objective, against the
/// median-to-p75 white. At 0, a pair is measured as before, and the area is
/// only reported. At 1, a pair is measured by the area alone.
///
/// The lab keeps it at 0. The test was loveletter-compile's `kern_fidelity`
/// with `KERN_KNOBS=area_weight=…`, on 2026-10-14, over every macOS font
/// with kerning that can be read: 66 tables of 200 pairs or more, and 119
/// Latin and 27 Cyrillic texts. The results:
/// - Up to 0.05, nothing in the tables moves (74.8 % of pairs within
///   tolerance, 63.4 % of big kerns with the right sign, 5.5 % false kerns).
///   The text's error, summed over every font and setting, falls by 0.1 %.
/// - From 0.1 to 0.3, the tables come 0.1 to 0.4 points nearer (75.2 %
///   within tolerance at 0.15 to 0.3), and Title Case text gains. But ALL
///   CAPS and prose lose.
/// - From 0.075, Arial's capitals lose more of their gain than the 3 points
///   that a guarded font may lose (60.5 % of the error removed at 0, 56.8 at
///   0.075, 54.1 at 0.15, 48.7 at 0.3).
/// - More Latin prose comes out worse than unkerned: 24 fonts at 0, 26 at
///   0.1, and 31 from 0.5, where the target allows 29.
/// - From 0.2, the big kerns lose their sign too (62.9 %, and 62.0 from
///   0.3).
///
/// No value tried brings the measure nearer the shipping fonts without
/// failing one of its targets.
const AREA_WEIGHT: f64 = 0.0;
/// A concavity closed above and below by the glyph's own ink (the mouth of
/// c, between E's arms, inside a parenthesis) is the glyph's own white. It
/// is read at most this many pens deep, as spacing reads it.
const NOTCH_DEPTH: f64 = 1.0;
/// A pocket is where the next letter tucks in: under T's bar, Y's arms or
/// Г's arm, or over L's foot. The eye reads it this many pens deep, deeper
/// than an open slope, because the overhang bounds it, and the two letters
/// look like one there. A side is a pocket for a pair when it shows no near
/// ink on at least [`POCKET_SHARE`] of the rows that the pair is measured
/// on. (o sits wholly under T's bar. V runs alongside A's diagonal, so A·V
/// is not a pocket.)
const POCKET_DEPTH: f64 = 1.5;
const POCKET_SHARE: f64 = 0.9;
/// A pair is measured where both glyphs have ink, widened by this many pens.
const MARGIN: f64 = 1.0;
/// Rows above the x-height count this much in the capital zone. (Fitted:
/// equal weight did best, so a capital pair is measured over its whole
/// height.)
const UPPER_WEIGHT: f64 = 1.0;
/// A kern smaller than this fraction of the font's stem unit is left out.
/// The unit is the one that every depth of the measure is counted in (see
/// [`KernModel::in_font`]): the font's own stem-to-stem rhythm, which in a
/// typical shipping face is 1.7 of its pens. When this limit was counted in
/// pens, a loosely spaced text face kept kerns far smaller than its designer
/// ever sets. Counted in the unit, the text of 119 shipping fonts improved:
/// - the kerning error removed rose from 3 % to 9 % in prose, from 28 % to
///   39 % in titles, and from 37 % to 43 % in capitals;
/// - the fonts left worse than unkerned fell from 52, 27 and 15 to 36, 11
///   and 11.
///
/// (Measured with `kern_fidelity`, the text test in loveletter-compile.)
const SMALLEST: f64 = 0.2;
/// The same, where either glyph is a Latin letter. Latin faces carry the
/// rhythm of their text in the sidebearings, and kern few small pairs. A
/// Cyrillic face of the same family kerns many (г, т, к, ж stand like small
/// capitals). Where the measure would kern a Latin pair by a fifth to a
/// third of the unit, the font kerns it too in fewer than half the cases,
/// however often the pair occurs in text. Fitted on the text of 119
/// shipping fonts, held out by family, both halves call for 0.3. At 0.3,
/// prose gets 15 % and capitals 48 %, with 22, 10 and 6 fonts worse than
/// unkerned. At 0.2, the figures are 9 % and 43 %, with 36, 11 and 11
/// (titles stay at 38 %). The cost is the font's own kerns of that size: on
/// the median table, the big kerns given the right sign fall from 69 % to
/// 55 %. The same faces' Cyrillic text does best at [`SMALLEST`].
const SMALLEST_LATIN: f64 = 0.3;
/// A kern under the smallest kept is not dropped outright. Between this
/// fraction of the smallest and the smallest itself, two letters keep a
/// reduced kern. It grows from nothing at this fraction to the whole
/// smallest at the top. So the kern that a pair gets never jumps where the
/// kern that it wants does not (see `settle`, and `shrink_from` for the
/// pairs that it applies to).
///
/// When kerns were dropped at the smallest, a pair that wanted a hair less
/// than the smallest got nothing, beside one that wanted a hair more. In a
/// heavy or loosely spaced face, the unit and so the smallest kern are
/// large, and that step shows. Neftyanochka Regular (a smallest of 40 units,
/// 0.44 of its pen) kerned A·V −50 but left A·G (wanting −33) and A·O
/// (−40.2) at 0, and AGATHA had a gap after each A. From 0.7, they are
/// kerned −15 and −40. With the reduced kern, a pair is never further from
/// what it wants than this fraction of the smallest. When dropped, it could
/// be a whole smallest away.
///
/// Measured on the text of the shipping faces of `kern_fidelity` (the text
/// test in loveletter-compile, 119 Latin and 27 Cyrillic, 2026-10-09), with
/// the reduction starting from 1 (dropped), 0.8, 0.75, 0.7, 0.65 and a half:
/// - the Latin text's error removed, the three settings together: 31.9,
///   33.6, 32.4, 32.6, 32.1 and 30.3 % at the median;
/// - the Cyrillic: 21.2, 22.3, 23.2, 23.2, 22.2 and 24.5 %;
/// - the Latin faces whose prose comes out worse than unkerned: 23, 23, 25,
///   27, 29 and 40 of 119;
/// - their capitals: 47.5, 45.4, 45.5, 44.7, 43.8 and 43.0 %.
///
/// On 32 text faces alone, the error summed over letter pairs was least
/// from 0.65. From 0.7, the Latin and Cyrillic text both gain. The big kerns
/// given the right sign rise from 57 % to 63 % (faces of 200 pairs and
/// more). The cost is four more faces whose Latin prose the measure leaves
/// worse than unkerned, and a lighter touch on capitals. Below 0.7, the
/// prose quickly gets worse.
///
/// The cost in pairs: latin-basic's table grows from 1639 to 1866 (its
/// built kerning from 27.6 to 30.5 KB), cyrillic-basic's from 2141 to 2370,
/// and each of Neftyanochka's three styles by a fifth to a quarter. Leaving
/// out reduced kerns under a quarter of the smallest saved a twentieth of
/// the pairs, but cost the text faces' Title Case 1.6 points, so they stay.
/// 1 drops every kern under the smallest, as before.
const SHRINK_FROM: f64 = 0.7;
/// Nowhere, in any direction, may a kern bring the ink of a pair nearer than
/// this fraction of the nearest approach between two of the font's stems.
/// That approach is stem to stem in a sans, and serif tip to serif tip in a
/// serif face. So a serif pair is not pushed apart for standing as its own
/// stems stand.
const NEAREST: f64 = 0.5;
/// The glyphs whose facing stems serve as "a straight stem" in each zone;
/// the first one that the font has is used. Kerning is measured against
/// the font's own stems, so a pair that its spacing already balanced gets
/// no kern.
pub(crate) const LOWERCASE_STEMS: [&str; 5] = ["n", "en-cy", "pe-cy", "l", "i"];
pub(crate) const CAPITAL_STEMS: [&str; 5] = ["H", "En-cy", "Pe-cy", "I", "N"];
/// The letters that the measure's unit is read from, straight on both
/// sides; the first one that the font has is used.
const UNIT_STEMS: [&str; 9] = ["l", "pe-cy", "en-cy", "i", "H", "En-cy", "Pe-cy", "I", "n"];
/// Text punctuation: what may sit next to a letter in a kern table. Symbols
/// (math, currency) and figures are left to their spacing, as shipping fonts
/// leave them.
///
/// The hyphens of Unicode (U+2010, U+2011) are here beside `-`, because a
/// font draws the three with one glyph, and a glyph is kerned only when
/// every one of its code points is in this list.
const TEXT_PUNCTUATION: &str = ".,:;'\"«»‹›()[]{}-\u{2010}\u{2011}!?¡¿‘’‚“”„…–—/";
/// The marks that shipping fonts actually kern against letters, all of them
/// by tucking under or over an overhang (guillemets after Г or У, in
/// Cyrillic fonts). Brackets, ? and ! are left to their spacing.
const TUCKING: &str = ".,:;-\u{2010}\u{2011}…'\"‘’‚“”„–—«»‹›";
/// Brackets and the two sentence marks: upright marks that stand beside a
/// letter without tucking under or over it. They are left to their spacing,
/// unless a model's [`KernModel::upright_marks`] kerns them by their slack,
/// as the tucking marks are kerned.
const UPRIGHT_MARKS: &str = "()[]{}!?¡¿";
/// The two sentence marks, upright and inverted: kerned beside a letter
/// only where they have real room to tuck (see [`SENTENCE_MARK_GATE`]).
const SENTENCE_MARKS: &str = "!?¡¿";

/// The role of a character in a Private Use script that the tool knows (see
/// [`crate::private_use_scripts`]).
fn private_use_role(c: char) -> Option<PrivateUseRole> {
    private_use_char(c).map(|p| p.role)
}

/// A mark of text punctuation: one of [`TEXT_PUNCTUATION`], or the
/// punctuation of a Private Use script (Tengwar's pusta), which uses the
/// rules of the sentence marks.
fn text_punctuation(c: char) -> bool {
    TEXT_PUNCTUATION.contains(c) || private_use_role(c) == Some(PrivateUseRole::SentencePunctuation)
}

/// An upright mark (see [`UPRIGHT_MARKS`]). The punctuation of a Private
/// Use script counts as one, as the sentence marks do.
fn upright_mark(c: char) -> bool {
    UPRIGHT_MARKS.contains(c) || private_use_role(c) == Some(PrivateUseRole::SentencePunctuation)
}

/// A sentence mark (see [`SENTENCE_MARKS`]), or the punctuation of a
/// Private Use script, which ends the script's sentences and phrases.
fn sentence_mark(c: char) -> bool {
    SENTENCE_MARKS.contains(c) || private_use_role(c) == Some(PrivateUseRole::SentencePunctuation)
}
/// The ten figures of text by their glyph names, as fonts and the templates
/// name them. Where they share one advance, the font's default figures are
/// tabular (see [`FigureNorm`]).
const FIGURE_NAMES: [&str; 10] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
];
/// Name suffixes of a separate set of tabular figures (`one.tf`, `one.tnum`,
/// `one.tosf`): the figures that a `tnum` feature puts in a table. They are
/// never kerned, so the columns that they set line up.
const TABULAR_FIGURE_SUFFIXES: [&str; 5] = ["tf", "tnum", "tosf", "otnum", "tab"];
/// Name suffixes of figure alternates for text (`one.pnum`, `one.lf`,
/// `one.osf`). Each has its own width and is kerned as proportional figures
/// are. Any other figure alternate (a superior, a numerator) keeps its
/// spacing.
const PROPORTIONAL_FIGURE_SUFFIXES: [&str; 6] = ["pnum", "lf", "osf", "onum", "lnum", "pf"];
/// Tabular figures share one advance, so a narrow figure stands in more
/// white than the figures' own spacing gives it (see [`FigureNorm`]). Two
/// 1s of Helvetica stand 610 units apart, where two 2s stand 149 apart. Two
/// padded figures close this fraction of the padding between them, and the
/// font's voice scales it with its capitals. A column of figures that holds
/// the pair shifts by as much. That is the cost of text that looks even,
/// and the shipping fonts that kern their tabular figures pay it too. Of the
/// 132 system fonts with tabular figures, 18 kern `1·1`. They kern it at 16
/// to 92 hundredths of the padding that this code measures, with 36 at the
/// median (35 and 53 on the two halves of the fonts split by name).
/// Helvetica's −151 is a third of its 457.
const FIGURE_PADDING: f64 = 0.35;
/// A tabular figure's side counts as padded where it stands at least this
/// many units (see [`KernModel::in_font`]) further in than the figures' own
/// spacing. In most faces, the 1 is padded on both sides, and a figure that
/// fills the width is padded on neither. With no threshold, every pair of
/// figures a little narrower than the norm closed up too. Then the numbers
/// text of the fonts that kern their tabular figures came out worse than
/// unkerned in 16 of 24. At a quarter, it came out worse in 3. At a half, no
/// font's 1s were kerned at all.
const PADDED_FROM: f64 = 0.25;
/// Figures that have their own widths are kerned as capitals are, by this
/// fraction of the capitals' fraction. Measured over the numbers text of the
/// 30 system fonts with proportional figures that kern them (2026-10-02):
/// - the whole fraction removed 9.6 % of the unkerned text's error at the
///   median, with 13 fonts worse than unkerned;
/// - nine tenths: 7.1 % (11 worse);
/// - three quarters: 6.8 % (6);
/// - a quarter more: −9.2 % (20).
const FIGURE_SHARE: f64 = 1.0;
/// The smallest kern kept for a pair with a figure in it, in units. It is
/// larger than for letters, because the kerns that the fonts give figures
/// beside figures are mostly small. Kerning the pairs that they leave alone
/// cost more than the small kerns gained. Over the same 30 fonts:
/// - 2.6 % at a fifth of the unit (14 worse; the day before);
/// - 9.4 % at three tenths (12);
/// - 9.6 % at four tenths (13);
/// - 7.7 % at a half (9).
///
/// The result is flat between three and four tenths. The two halves of the
/// fonts split by name both chose four tenths the day before, and three and
/// four tenths on 2026-10-02.
const FIGURE_SMALLEST: f64 = 0.4;
/// A mark beside a figure of a tabular set keeps the figure's width. When
/// such marks were kerned by their slack, as beside proportional figures,
/// the numbers text of the fonts that kern their tabular figures came out
/// worse than unkerned in 17 of 24. (The fonts kern a 7 before a comma, 8 of
/// 133, and seldom any other mark.)
const TABULAR_MARKS: f64 = 0.0;

/// The blur that the eye sees edges through, as a Gaussian's sigma in pens;
/// `0` reads the outline (see `blurred_edges`). Measured against the
/// shipping fonts, a blur of 0.3 or 0.5 pen does worse than the cone at
/// every cone slope (149 and 144 of 168 fitted, against 155). The cone is
/// already the eye's low-pass filter across rows, and a blur on top of it
/// only softens edges that the measure needs. Kept as a setting for a lab;
/// off by default.
const BLUR: f64 = 0.0;
/// How much more the nearest rows of a pair weigh than the rest, per pen of
/// extra white. 0 reads every row the same. Above 0, the measure focuses on
/// the closest approach (о against д's foot), as the eye does.
const CLOSE_WEIGHT: f64 = 0.0;
/// The fraction of measured rows without near ink at which a side starts to
/// count as a pocket. It counts fully as one at [`POCKET_SHARE`]. When the
/// two are equal, the pocket is all or nothing.
const POCKET_FROM: f64 = 0.9;
/// The fraction of the pull that a pair of each kind is kerned by (see
/// [`PairKind`]). This is a designer's policy, and it differs from face to
/// face by a factor of three, so a font's voice scales these. The defaults
/// are the medians over the shipping fonts of the fidelity benchmark.
const SHARE_CAPITALS: f64 = 0.5;
const SHARE_CAPITAL_LOWER: f64 = 0.5;
const SHARE_LOWERCASE: f64 = 0.45;
/// A lowercase letter before a capital is rare in text and most faces
/// leave it alone or kern it lightly.
const SHARE_LOWER_CAPITAL: f64 = 0.25;
/// A mark of punctuation moves in under (or over) a letter's overhang by
/// this fraction of the slack. Low marks (a period under P's bowl), marks at
/// mid height (a hyphen after T) and high marks (a quote after A) each have
/// their own fraction.
const SHARE_MARK_LOW: f64 = 0.4;
const SHARE_MARK_MID: f64 = 0.3;
const SHARE_MARK_HIGH: f64 = 0.2;
/// A pair with less slack than this fraction of the distance between two
/// stems gets no negative kern, however open its white looks. The two
/// letters already stand as near as their extremes allow, and the designer
/// chose the white beside them with the sidebearings (K·i, T·H, N·o).
const SLACK_GATE: f64 = 0.1;
/// The slope of the cone that slack is read through, as for [`CONE`]; `0`
/// reads each row by itself.
const SLACK_CONE: f64 = 0.0;
/// A pair is pushed apart only when its ink, unkerned, comes nearer than
/// this fraction of the stems' nearest approach: overlapping or almost
/// touching. Nearness that the designer spaced is intended, and it stays.
const TOUCH: f64 = 0.12;
/// A mark's slack is read in the plane: how far it can move in while its
/// ink stays at least this fraction of the stems' nearest approach away
/// from the letter's ink, in every direction. A quote above a lowercase
/// letter shares no row with it, and still has only so much room over its
/// shoulder. `0` reads row by row, as letters are read.
const MARK_CLEARANCE: f64 = 1.0;
/// Brackets, `?` and `!` beside a letter are left to their spacing (see
/// [`KernModel::upright_marks`]). Kerning them by their slack, as the
/// tucking marks are kerned, was tried on the text of 120 Latin and 27
/// Cyrillic shipping fonts. The fonts' own tables hardly kern them (0.7 of
/// the 106 thousandths that the marks' unkerned error sums to over the Latin
/// fonts). Kerned by their slack, they ended up further from those tables
/// in 101 of the 120 (74 at half the fraction, 70 when only touching ink was
/// pushed apart). Both halves of the family split agreed, and no setting's
/// median rose.
const UPRIGHT_MARKS_SHARE: f64 = 0.0;
/// In a font whose designer kerned a `?` or `!` by hand, the measure kerns
/// the others by their slack too. It does so only where that slack is at
/// least this many of the stems' gaps. An example is the hook of `?` over
/// the open shoulder of `ь` or `Ъ`, where the mark stands visibly apart.
/// Beside a round or straight side (`о?`, `н!`), they keep their spacing.
/// Every other font leaves them alone, as shipping fonts do. When they were
/// kerned this way in every font, they gave 5 false kerns on the pairs that
/// shipping fonts all leave at 0 (`Ъ?`, `ё?`, `p?`, ...), and cost 0.6
/// points of the Latin text's mean (see [`UPRIGHT_MARKS_SHARE`]). `0` leaves
/// every sentence mark alone.
const SENTENCE_MARK_GATE: f64 = 1.0;
/// Ink that sticks out of a straight stem by no more than this many of the
/// font's own serifs is a serif, and makes no slack (see `serifed_stem`).
/// The font's serifs are read off its stem letters (see
/// [`KernModel::in_font`]). Ink that sticks out further is an arm or a bar
/// (T's bar, ъ's flag), and stays part of the side. A font whose stem
/// letters have no serif has no serifs anywhere, so every side is read as
/// it is. `0` reads every side as it is, in every font.
const SERIF_REACH: f64 = 1.3;
/// A side is a straight stem where its edge stays within this many units
/// of its middle row's edge on three rows in five.
const STEM_STRAIGHT: f64 = 0.05;
/// How many hand pairs are enough to fit a voice from, when the font has no
/// voice set. The first one already teaches (see
/// [`crate::voice_learning::VoiceLearning::DEFAULT`]).
pub const VOICE_FIT_MIN: usize = 1;
/// What a voice that counts its hand pairs weighs them against: this many
/// pairs that agree with the measure. It is as if this many pairs of the
/// kind had already confirmed the kind's own fraction. (See
/// [`crate::voice_learning::VoiceLearning::COUNTED`]: how the voice learned
/// before it weighed each pair by the text that the pair affects.) This is
/// also how much one undo is worth beside the measure's own: one pair
/// against these.
pub const VOICE_PRIOR: f64 = 3.0;

/// The version of the measure: of what `kern auto` gives a font from its
/// shapes. A font remembers the version that its table was made by. While
/// that is not this version, nothing kerns the font again on its own. So a
/// finished font's table never moves because the tool was upgraded, only
/// when a person runs `kern auto` again (see [`crate::auto_kerning`]). Raise
/// this whenever a change to the constants above, or to the measure itself,
/// moves the table of any font. The CLI test
/// `the_measure_and_its_version_move_together` records the tables that the
/// templates get beside this number, and fails when they move under the
/// same version. 0 is a table made before versions were kept.
/// - 3 (2026-10-04): a scan through a point of an outline counts the
///   crossing there once. Spacing reads its rows through the middle of each
///   band of the zone instead of along its lines. So spacing (and the kerns
///   of a spaced font) move.
/// - 4 (2026-10-09): two letters that want a little less than the smallest
///   kern kept get a reduced kern instead of none ([`SHRINK_FROM`]). A class
///   member reads its class's kern, unless the two differ by the smallest
///   kern kept, counting no kern as 0.
/// - 5 (2026-10-13): a pair is measured by the distribution of its white
///   over the height, instead of one capped mean. The open part (the
///   median-to-p75 white) is the objective, and the near point (p10) is a
///   floor that the kern never crowds past. The depth cap adapts to the
///   letters' own counters instead of a fixed number of pens.
/// - 6 (2026-10-13): white open to the top or the bottom (under an arm,
///   beside a diagonal) counts less than enclosed white, by
///   [`OPEN_DISCOUNT`]. So the hole under Г's arm or Т's bar does not count
///   as a gap that the kern tries to close.
/// - 7 and 8 (2026-10-19, 2026-10-20) were raised for drawing changes alone
///   (the dynamic pen, the terminals), not for the measure. A drawing change
///   does not make a font's table stale, so such a raise is not repeated.
///
/// The number only ever rises: a font kerned under 8 must never count as
/// current under a later measure that happens to be 8 again.
pub const KERN_MEASURE: u32 = 8;

/// Every setting of the kerning measure in one place, so that a lab can try
/// other values without touching the code, and the defaults stay the ones
/// above. Each setting is documented on the constant that it defaults to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KernModel {
    pub blur: f64,
    pub cone: f64,
    pub near: f64,
    pub falloff: f64,
    pub open_depth: f64,
    pub notch_depth: f64,
    pub pocket_depth: f64,
    /// How deep a side's open white is read into the letter's own counter,
    /// as a fraction of the counter (see [`COUNTER_DEPTH`]).
    pub counter_depth: f64,
    /// The smallest fraction of the stems' white that the near point of a
    /// pair keeps (see [`NEAR_FLOOR`]); 0 removes the floor.
    pub near_floor: f64,
    /// The fraction of the stems' white that the open part (median-to-p75)
    /// is brought to (see [`OPEN_TARGET`]).
    pub open_target: f64,
    /// How much less a row of open white counts than enclosed white, as a
    /// fraction (see [`OPEN_DISCOUNT`]); 0 reads every row the same.
    pub open_discount: f64,
    /// How deep each side's white is read for the pair's area, in pen
    /// widths (see [`AREA_DEPTH`]).
    pub area_depth: f64,
    /// The area's weight in the objective (see [`AREA_WEIGHT`]); 0 only
    /// reports the area and measures by the open part alone.
    pub area_weight: f64,
    pub pocket_share: f64,
    pub margin: f64,
    pub upper_weight: f64,
    pub smallest: f64,
    pub smallest_latin: f64,
    /// The fraction of the smallest kern kept above which a smaller kern is
    /// kept in reduced form rather than dropped (see [`SHRINK_FROM`]); 1
    /// drops it.
    pub shrink_from: f64,
    pub nearest: f64,
    pub close_weight: f64,
    pub pocket_from: f64,
    pub share_capitals: f64,
    pub share_capital_lower: f64,
    pub share_lowercase: f64,
    pub share_lower_capital: f64,
    pub share_mark_low: f64,
    pub share_mark_mid: f64,
    pub share_mark_high: f64,
    pub slack_gate: f64,
    pub slack_cone: f64,
    pub touch: f64,
    pub mark_clearance: f64,
    /// The fraction of their slack that brackets, `?` and `!` are kerned by
    /// beside a letter, on top of their height's fraction. 0 leaves them to
    /// their spacing (see [`UPRIGHT_MARKS`]).
    pub upright_marks: f64,
    /// The slack, in stems' gaps, that `?` and `!` need beside a letter
    /// before they are kerned by it. 0 leaves them to their spacing (see
    /// [`SENTENCE_MARK_GATE`]).
    pub sentence_mark_gate: f64,
    pub serif_reach: f64,
    /// The fraction of a tabular figure's padding that a pair closes (see
    /// [`FIGURE_PADDING`]), scaled by the voice's capitals.
    pub figure_padding: f64,
    /// How much padding, in units, makes a figure's side padded (see
    /// [`PADDED_FROM`]).
    pub padded_from: f64,
    /// What a pair with a figure in it is kerned by: its kind's fraction
    /// times this (see [`FIGURE_SHARE`]).
    pub figure_share: f64,
    /// The smallest kern kept for a pair with a figure in it, in units (see
    /// [`FIGURE_SMALLEST`]).
    pub figure_smallest: f64,
    /// The fraction of its slack that a mark beside a figure of a tabular set
    /// is kerned by. 0 leaves such a pair to the figure's width (see
    /// [`TABULAR_MARKS`]).
    pub tabular_marks: f64,
    /// The length that every depth, falloff and threshold above is counted
    /// in, in font units: the font's own stem-to-stem distance over 1.2 (see
    /// [`KernModel::in_font`]). `None` until the model is set in a font;
    /// until then, a glyph's pen is used instead.
    pub unit: Option<f64>,
    /// How far a serif sticks out of a stem in this font, `[lowercase,
    /// capital]`, in font units. [`KernModel::in_font`] reads it off the
    /// font's own stem letters. It is 0 in a sans, and until the model is
    /// set in a font.
    pub serif: [f64; 2],
}

impl KernModel {
    /// The model in a font's voice: each kind of pair is kerned by the
    /// font's multiple of the measure's own fraction.
    pub fn voiced(&self, v: &Voice) -> KernModel {
        let mut m = *self;
        m.share_capitals *= v.capitals;
        m.share_capital_lower *= v.capital_lower;
        m.share_lowercase *= v.lowercase;
        m.share_lower_capital *= v.lower_capital;
        // Lining figures stand as capitals do, and are kerned in the
        // capitals' voice.
        m.figure_padding *= v.capitals;
        for share in [
            &mut m.share_mark_low,
            &mut m.share_mark_mid,
            &mut m.share_mark_high,
        ] {
            *share *= v.punctuation;
        }
        m
    }
}

impl Default for KernModel {
    fn default() -> Self {
        KernModel {
            blur: BLUR,
            cone: CONE,
            near: NEAR,
            falloff: FALLOFF,
            open_depth: OPEN_DEPTH,
            notch_depth: NOTCH_DEPTH,
            pocket_depth: POCKET_DEPTH,
            counter_depth: COUNTER_DEPTH,
            near_floor: NEAR_FLOOR,
            open_target: OPEN_TARGET,
            open_discount: OPEN_DISCOUNT,
            area_depth: AREA_DEPTH,
            area_weight: AREA_WEIGHT,
            pocket_share: POCKET_SHARE,
            margin: MARGIN,
            upper_weight: UPPER_WEIGHT,
            smallest: SMALLEST,
            smallest_latin: SMALLEST_LATIN,
            shrink_from: SHRINK_FROM,
            nearest: NEAREST,
            close_weight: CLOSE_WEIGHT,
            pocket_from: POCKET_FROM,
            share_capitals: SHARE_CAPITALS,
            share_capital_lower: SHARE_CAPITAL_LOWER,
            share_lowercase: SHARE_LOWERCASE,
            share_lower_capital: SHARE_LOWER_CAPITAL,
            share_mark_low: SHARE_MARK_LOW,
            share_mark_mid: SHARE_MARK_MID,
            share_mark_high: SHARE_MARK_HIGH,
            slack_gate: SLACK_GATE,
            slack_cone: SLACK_CONE,
            touch: TOUCH,
            mark_clearance: MARK_CLEARANCE,
            upright_marks: UPRIGHT_MARKS_SHARE,
            sentence_mark_gate: SENTENCE_MARK_GATE,
            serif_reach: SERIF_REACH,
            figure_padding: FIGURE_PADDING,
            padded_from: PADDED_FROM,
            figure_share: FIGURE_SHARE,
            figure_smallest: FIGURE_SMALLEST,
            tabular_marks: TABULAR_MARKS,
            unit: None,
            serif: [0.0; 2],
        }
    }
}

/// Whether a pair that the designer kerned by hand, to anything but 0, has
/// a question or exclamation mark on one side, either itself or in a class.
pub(crate) fn kerns_a_sentence_mark_by_hand(font: &Font) -> bool {
    let is_mark = |name: &str| {
        font.glyphs
            .get(name)
            .is_some_and(|g| !g.unicodes.is_empty() && g.unicodes.iter().all(|c| sentence_mark(*c)))
    };
    let holds_mark = |side: &str| match font.groups.get(side) {
        Some(members) => members.iter().any(|m| is_mark(m)),
        None => is_mark(side),
    };
    font.hand_kerning.iter().any(|(left, rights)| {
        rights.iter().any(|right| {
            font.kerning
                .get(left)
                .and_then(|row| row.get(right))
                .is_some_and(|v| *v != 0.0)
                && (holds_mark(left) || holds_mark(right))
        })
    })
}

/// Two stems stand this many pens apart in a font spaced by the default rule
/// (see [`SpacingRule`]): each stem's sidebearing is 0.6 of its pen, so the
/// distance is `2 × 0.6`. The measure's constants were fitted on fonts
/// spaced this way, so its unit is the stem-to-stem distance over this.
const STEMS_APART: f64 = 1.2;

impl KernModel {
    /// The model with its unit set from the font: the distance between two
    /// of the font's own stems (n beside n, or else H beside H), over
    /// [`STEMS_APART`]. A sans spaced by the default rule gives its pen,
    /// and nothing changes. Some faces are spaced wider or tighter than
    /// their stems are thick (most serif text faces, a loosely spaced
    /// display face). They get depths and falloffs in proportion to their
    /// own rhythm, so an open pair still counts as more open than two stems.
    /// With a `tightness`, flat stems that far apart are used instead. The
    /// unit is kept within a half to three times the pen, for a face whose
    /// stem letter is not a stem.
    pub fn in_font(&self, font: &Font, tightness: Option<f64>) -> Result<KernModel> {
        let mut m = *self;
        // `?` and `!` follow the designer. Shipping fonts leave them to their
        // spacing, so the measure kerns them only in a font whose designer
        // kerned one by hand (see [`SENTENCE_MARK_GATE`]).
        if m.sentence_mark_gate > 0.0 && !kerns_a_sentence_mark_by_hand(font) {
            m.sentence_mark_gate = 0.0;
        }
        if m.unit.is_some() {
            return Ok(m);
        }
        let pen = font.style.pen.width;
        if let Some(t) = tightness {
            m.unit = Some(2.0 * pen * t / STEMS_APART);
            return Ok(m);
        }
        // A letter with a straight stem on both sides, so that the distance
        // is from stem to stem, not from a shoulder (n's right side recedes).
        let stem = UNIT_STEMS
            .iter()
            .filter_map(|n| font.glyphs.get(*n))
            .find(|g| !g.outline.is_empty());
        let Some(stem) = stem else {
            return Ok(m);
        };
        let Some(profile) = crate::kern_profiles::profile_of(stem, &kern_band(font))? else {
            return Ok(m);
        };
        let mut gaps: Vec<f64> = profile
            .edges
            .iter()
            .filter(|[right, _]| !right.is_nan())
            .map(|[right, left]| right + left)
            .collect();
        if gaps.is_empty() {
            return Ok(m);
        }
        gaps.sort_by(f64::total_cmp);
        let pen = font.pen_of(stem).width;
        let unit = gaps[gaps.len() / 2] / STEMS_APART;
        let unit = unit.clamp(0.5 * pen, 3.0 * pen);
        m.unit = Some(unit);
        // The font's serif, for each case: how far the outermost ink of its
        // stem letter sticks out past the stem, on the side where it sticks
        // out more. Nothing longer than two strokes is a serif.
        for (case, names) in [LOWERCASE_STEMS, CAPITAL_STEMS].iter().enumerate() {
            let Some(letter) = names
                .iter()
                .filter_map(|n| font.glyphs.get(*n))
                .find(|g| !g.outline.is_empty())
            else {
                continue;
            };
            let Some(profile) = crate::kern_profiles::profile_of(letter, &kern_band(font))? else {
                continue;
            };
            let stroke = font.pen_of(letter).width;
            // In an italic the stem slants, so its sides are read in the
            // slanted frame, as every glyph's are (see `leaned`).
            let lean = (-font.metrics.italic_angle).to_radians().tan();
            let band = kern_band(font);
            let sides = leaned(
                &[0, 1].map(|side| {
                    profile
                        .edges
                        .iter()
                        .map(|e| (!e[side].is_nan()).then_some(e[side]))
                        .collect::<Vec<Option<f64>>>()
                }),
                lean,
                band.bottom,
                font.metrics.x_height / 2.0,
            );
            m.serif[case] = [0, 1]
                .map(|side| {
                    let edges = &sides[side];
                    let least = edges
                        .iter()
                        .flatten()
                        .copied()
                        .fold(f64::INFINITY, f64::min);
                    serifed_stem(edges, unit, 2.0 * stroke).map_or(0.0, |stem| stem - least)
                })
                .into_iter()
                .fold(0.0, f64::max);
        }
        Ok(m)
    }

    /// Set one setting by name, for a lab; `false` for an unknown name.
    pub fn set_knob(&mut self, name: &str, v: f64) -> bool {
        let slot = match name {
            "blur" => &mut self.blur,
            "cone" => &mut self.cone,
            "near" => &mut self.near,
            "falloff" => &mut self.falloff,
            "open_depth" => &mut self.open_depth,
            "notch_depth" => &mut self.notch_depth,
            "pocket_depth" => &mut self.pocket_depth,
            "counter_depth" => &mut self.counter_depth,
            "near_floor" => &mut self.near_floor,
            "open_target" => &mut self.open_target,
            "open_discount" => &mut self.open_discount,
            "area_depth" => &mut self.area_depth,
            "area_weight" => &mut self.area_weight,
            "pocket_share" => &mut self.pocket_share,
            "pocket_from" => &mut self.pocket_from,
            "margin" => &mut self.margin,
            "upper_weight" => &mut self.upper_weight,
            "close_weight" => &mut self.close_weight,
            "smallest" => &mut self.smallest,
            "smallest_latin" => &mut self.smallest_latin,
            "shrink_from" => &mut self.shrink_from,
            "nearest" => &mut self.nearest,
            "share_capitals" => &mut self.share_capitals,
            "share_capital_lower" => &mut self.share_capital_lower,
            "share_lowercase" => &mut self.share_lowercase,
            "share_lower_capital" => &mut self.share_lower_capital,
            "share_mark_low" => &mut self.share_mark_low,
            "share_mark_mid" => &mut self.share_mark_mid,
            "share_mark_high" => &mut self.share_mark_high,
            "slack_gate" => &mut self.slack_gate,
            "slack_cone" => &mut self.slack_cone,
            "touch" => &mut self.touch,
            "mark_clearance" => &mut self.mark_clearance,
            "upright_marks" => &mut self.upright_marks,
            "sentence_mark_gate" => &mut self.sentence_mark_gate,
            "serif_reach" => &mut self.serif_reach,
            "figure_padding" => &mut self.figure_padding,
            "padded_from" => &mut self.padded_from,
            "figure_share" => &mut self.figure_share,
            "figure_smallest" => &mut self.figure_smallest,
            "tabular_marks" => &mut self.tabular_marks,
            _ => return false,
        };
        *slot = v;
        true
    }
}

/// Where a font's kerning voice came from.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case", tag = "source")]
pub enum VoiceSource {
    /// `kern voice set`, or fitted and kept on the font.
    Set,
    /// Learned on the fly from what the person set by hand. `pairs` is the
    /// number of glyph pairs that are kerned in text by the hand pairs that
    /// the measure pulls. This counts through their classes, so a hand pair
    /// carried onto several classes reaches the same pairs that it did whole.
    /// `text` is the fraction of the gaps in the font's text that these pairs
    /// cover, with each script's word list counting equally; `None` where no
    /// list was read. For a voice fitted to a reference font, `pairs` is the
    /// number of the reference's pairs read.
    Fitted { pairs: usize, text: Option<f64> },
    /// The measure's own: no voice set and no hand pair to learn from.
    Plain,
}

/// The voice that `kern auto` kerns a font in: the one set on it; or else
/// the one that its hand pairs teach, from the first pair on (see
/// [`crate::voice_learning::VoiceLearning::DEFAULT`]); or else the
/// measure's own.
pub fn effective_voice(font: &Font) -> Result<(Voice, VoiceSource)> {
    effective_voice_learned(font, &crate::voice_learning::VoiceLearning::DEFAULT)
}

/// [`effective_voice`], learned the way that `learning` specifies.
pub fn effective_voice_learned(
    font: &Font,
    learning: &crate::voice_learning::VoiceLearning,
) -> Result<(Voice, VoiceSource)> {
    if let Some(v) = font.voice {
        return Ok((v, VoiceSource::Set));
    }
    if font.hand_kerning.is_empty() {
        return Ok((Voice::default(), VoiceSource::Plain));
    }
    let fit = learn_voice(font, &[], learning)?;
    if fit.pairs >= VOICE_FIT_MIN {
        return Ok((
            fit.voice,
            VoiceSource::Fitted {
                pairs: fit.letter_pairs,
                text: fit.text,
            },
        ));
    }
    Ok((Voice::default(), VoiceSource::Plain))
}

/// The model that `kern auto` runs a font with, in its effective voice.
pub fn effective_model(font: &Font) -> Result<(KernModel, Voice, VoiceSource)> {
    let (voice, source) = effective_voice(font)?;
    Ok((KernModel::default().voiced(&voice), voice, source))
}

/// The pairs kerned by hand with their values, as glyph pairs. A class name
/// stands for its first member, which is the glyph that the class was
/// measured by.
pub fn hand_pair_values(font: &Font) -> Vec<(String, String, f64)> {
    let mut out = Vec::new();
    for (left, rights) in &font.hand_kerning {
        for right in rights {
            let Some(v) = font.kerning.get(left).and_then(|r| r.get(right)) else {
                continue;
            };
            let (Some(l), Some(r)) = (representative(font, left), representative(font, right))
            else {
                continue;
            };
            out.push((l, r, *v));
        }
    }
    out
}

/// The glyph that a kerning side is measured by: itself, or a class's first
/// member. `None` for a class with no members left.
pub fn representative(font: &Font, side: &str) -> Option<String> {
    if side.starts_with(KERN_GROUP_LEFT) || side.starts_with(KERN_GROUP_RIGHT) {
        font.groups.get(side).and_then(|m| m.first().cloned())
    } else {
        font.glyphs.contains_key(side).then(|| side.to_owned())
    }
}

/// What `each` returns for every one of `pairs` under `m`. The model is set
/// in the font, and its stems are found once. Every glyph that the pairs
/// name is read once, and `each` is called on the two readings of a pair.
/// `None` for a pair with a glyph that is missing or has no outline.
fn of_pairs<T>(
    m: &KernModel,
    font: &Font,
    pairs: &[(String, String)],
    tightness: Option<f64>,
    each: impl Fn(&KernModel, &Measured, &Measured, &Stems) -> Option<T>,
) -> Result<Vec<Option<T>>> {
    let rule = SpacingRule {
        tightness: tightness.unwrap_or(SpacingRule::default().tightness),
        ..Default::default()
    };
    let m = &m.in_font(font, tightness)?;
    let stems = Stems::of(m, font, &rule, tightness)?;
    let mut reads: std::collections::HashMap<&str, Option<Measured>> =
        std::collections::HashMap::new();
    for (l, r) in pairs {
        for name in [l.as_str(), r.as_str()] {
            if !reads.contains_key(name) {
                let read = match font.glyphs.get(name) {
                    Some(g) => measured(m, font, g)?,
                    None => None,
                };
                reads.insert(name, read);
            }
        }
    }
    Ok(pairs
        .iter()
        .map(|(l, r)| match (&reads[l.as_str()], &reads[r.as_str()]) {
            (Some(l), Some(r)) => each(m, l, r, &stems),
            _ => None,
        })
        .collect())
}

/// The tightest kern that each of `pairs` takes before its ink overlaps or
/// almost touches, in the font's own shapes. (Almost touching means nearer
/// than the touch distance at which the measure pushes pairs apart.) Every
/// glyph is read once. `None` where a glyph is missing or has no outline,
/// and where no ink of the two comes within reach at any kern.
pub(crate) fn touching_kerns(
    font: &Font,
    pairs: &[(String, String)],
    tightness: Option<f64>,
) -> Result<Vec<Option<f64>>> {
    let (m, _, _) = effective_model(font)?;
    of_pairs(&m, font, pairs, tightness, |m, l, r, stems| {
        let (_, stem) = stem_for(m, font, l, r, stems);
        let kern = tightest_kern(l, r, m.touch * stem.nearest);
        kern.is_finite().then_some(kern)
    })
}

/// What the measure gives each of `pairs` under `m`, with every glyph read
/// once. `None` where the measure or the kerning policy leaves the pair
/// alone (a figure, a symbol, two marks). What the whole-font run never
/// pairs is never kerned here either.
pub fn kern_pairs_with(
    m: &KernModel,
    font: &Font,
    pairs: &[(String, String)],
    tightness: Option<f64>,
) -> Result<Vec<Option<f64>>> {
    of_pairs(m, font, pairs, tightness, |m, l, r, stems| {
        kern_between(m, font, l, r, stems)
    })
}

/// The pull of each of `pairs` under `m`, with its kind, with every glyph
/// read once. `None` where the pair is never kerned.
pub fn pull_pairs(
    m: &KernModel,
    font: &Font,
    pairs: &[(String, String)],
    tightness: Option<f64>,
) -> Result<Vec<Option<(PairKind, f64)>>> {
    of_pairs(m, font, pairs, tightness, |m, l, r, stems| {
        pull(m, font, l, r, stems)
    })
}

/// A voice fitted to a set of pairs, and how well it fits.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct VoiceFit {
    pub voice: Voice,
    /// The pairs that the fit read: those that the measure pulls at all.
    pub pairs: usize,
    /// The glyph pairs that text kerns by the hand pairs that the fit read,
    /// through their classes (for a reference's table, the reference's pairs
    /// read).
    pub letter_pairs: usize,
    /// The fraction of the gaps in the font's text that these pairs cover,
    /// with each script's word list counting equally; `None` where no list
    /// was read.
    pub text: Option<f64>,
    /// The mean distance left between the fitted kerns and the targets, in
    /// font units: what the voice cannot explain.
    pub residual: f64,
}

/// A kind of pair needs this many targets (by weight) for a fraction of its
/// own; with fewer, it keeps the measure's fraction.
const VOICE_FIT_KIND_MIN: usize = 3;

/// Fit a voice to `targets`: the (left, right, kern) that a designer wants,
/// from the font's own hand pairs or from a reference's table on the same
/// shapes. For each kind of pair, the fit finds the fraction of the pull
/// that comes nearest to the targets by least squares
/// (`−Σ target·pull / Σ pull²`). A target of 0 is a vote against kerning its
/// pair, and lowers the fraction. A kind with fewer than
/// [`VOICE_FIT_KIND_MIN`] targets keeps the measure's own fraction.
pub fn fit_voice(
    font: &Font,
    targets: &[(String, String, f64)],
    tightness: Option<f64>,
) -> Result<Voice> {
    Ok(fit_voice_report(font, targets, tightness)?.voice)
}

/// [`fit_voice`], with how many pairs it read and how much it left
/// unexplained.
pub fn fit_voice_report(
    font: &Font,
    targets: &[(String, String, f64)],
    tightness: Option<f64>,
) -> Result<VoiceFit> {
    fit_voice_with(&KernModel::default(), font, targets, tightness)
}

/// [`fit_voice_report`] against another model's fractions.
pub fn fit_voice_with(
    base: &KernModel,
    font: &Font,
    targets: &[(String, String, f64)],
    tightness: Option<f64>,
) -> Result<VoiceFit> {
    fit_voice_weighed(base, font, targets, &[], tightness)
}

/// A kern that the measure gave a pair and that a person took back, by
/// undoing the `kern auto` that set it right after it ran. It is a vote
/// against the value, which the next `kern voice fit` reads beside the hand
/// pairs. The vote is kept in the history, as the change that waits to be
/// redone. Redoing the change withdraws the vote, and the next change
/// discards it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct KernVote {
    pub left: String,
    pub right: String,
    /// The kern that the measure had given the pair.
    pub rejected: f64,
    /// The kern that the person went back to: the fit's target for the pair.
    pub kept: f64,
    /// This pair's part of the one vote that the undo counts as. An undo is
    /// one vote, however many pairs it took back, so each of `n` pairs counts
    /// `1/n`. A person who undoes a whole table has said one "no", and has
    /// not looked at four hundred pairs. (The voice weighs the parts by how
    /// often text sets each pair; see `voice_learning::UNDO_SHARE_OF_PRIOR`.)
    pub weight: f64,
}

/// The votes in `undone`, a change that was taken back, for `font` as it is
/// now. Empty unless the change did nothing but kern by measure. A pair
/// kerned by hand since then is not a vote: its hand value is already a
/// target.
pub fn kern_votes_of(undone: &Op, font: &Font) -> Vec<KernVote> {
    fn flat<'a>(op: &'a Op, out: &mut Vec<&'a Op>) {
        match op {
            Op::Batch { ops, .. } => ops.iter().for_each(|o| flat(o, out)),
            other => out.push(other),
        }
    }
    let mut ops = Vec::new();
    flat(undone, &mut ops);
    let only_kerns = ops.iter().all(|op| match op {
        Op::SetKern { by_hand, .. } => !by_hand,
        Op::SetGroup { name, .. } => {
            name.starts_with(KERN_GROUP_LEFT) || name.starts_with(KERN_GROUP_RIGHT)
        }
        Op::SetVoice { .. } | Op::SetAutoKerning { .. } => true,
        _ => false,
    });
    if !only_kerns {
        return Vec::new();
    }
    // A class that the change made is gone again, but its first member is
    // recorded in the change itself.
    let glyph_of = |side: &str| -> Option<String> {
        ops.iter()
            .find_map(|op| match op {
                Op::SetGroup { name, members } if name == side => members.first().cloned(),
                _ => None,
            })
            .or_else(|| representative(font, side))
    };
    let mut votes = Vec::new();
    for op in &ops {
        let Op::SetKern {
            left,
            right,
            value: Some(rejected),
            ..
        } = op
        else {
            continue;
        };
        let (Some(l), Some(r)) = (glyph_of(left), glyph_of(right)) else {
            continue;
        };
        if !font.glyphs.contains_key(&l) || !font.glyphs.contains_key(&r) {
            continue;
        }
        let kept = crate::layout::kern_value(font, &l, &r);
        if kept == *rejected || font.kerned_by_hand(&l, &r) {
            continue;
        }
        votes.push(KernVote {
            left: l,
            right: r,
            rejected: *rejected,
            kept,
            weight: 0.0,
        });
    }
    let weight = 1.0 / votes.len().max(1) as f64;
    for vote in &mut votes {
        vote.weight = weight;
    }
    votes
}

/// The voice that a font's own judgement teaches. It is fitted to the font's
/// hand pairs and `votes` together. Each is weighed by the amount of text
/// that it affects, and each kind's number is drawn toward the measure's
/// own (see [`crate::voice_learning::VoiceLearning::DEFAULT`]).
/// [`effective_voice`] kerns in this voice, and `kern voice fit` stores it
/// on the font. So storing the voice never changes the kerning that the
/// person has been looking at. A hand pair on a kind of pair moves that
/// kind's number from the first pair on, by as much text as it affects. A
/// kind that nobody touched keeps 1.
pub fn fit_voice_with_votes(font: &Font, votes: &[KernVote]) -> Result<VoiceFit> {
    learn_voice(font, votes, &crate::voice_learning::VoiceLearning::DEFAULT)
}

/// [`fit_voice_with_votes`], learned the way that `learning` specifies. A
/// lab uses this to compare ways of learning.
pub fn learn_voice(
    font: &Font,
    votes: &[KernVote],
    learning: &crate::voice_learning::VoiceLearning,
) -> Result<VoiceFit> {
    let lesson = crate::voice_learning::lesson(font, votes, learning);
    let drawn = Drawn {
        priors: lesson.priors,
        ratio_most: learning.ratio_most,
        huber: learning.huber,
    };
    let (mut fit, read) = fit_voice_drawn(
        &KernModel::default(),
        font,
        &lesson.targets,
        &lesson.weights,
        None,
        Some(&drawn),
    )?;
    // The pairs that the read hand pairs reach (votes reach nothing in the
    // table).
    let reached = lesson.reach.iter().zip(&read).filter(|(_, read)| **read);
    let (pairs, text) = reached.fold((0, 0.0), |(p, t), ((pairs, text), _)| (p + pairs, t + text));
    fit.letter_pairs = pairs;
    fit.text = (lesson.scripts > 0).then(|| {
        let share = text / lesson.scripts as f64;
        (share * 10_000.0).round() / 10_000.0
    });
    Ok(fit)
}

/// [`fit_voice_with`], with each target counting by its weight (1 where
/// `weights` is shorter than `targets`).
pub fn fit_voice_weighed(
    base: &KernModel,
    font: &Font,
    targets: &[(String, String, f64)],
    weights: &[f64],
    tightness: Option<f64>,
) -> Result<VoiceFit> {
    Ok(fit_voice_drawn(base, font, targets, weights, tightness, None)?.0)
}

/// How a fit of the person's own judgement is drawn toward the measure's
/// own fractions (1): what each voice number's targets are weighed against,
/// and how far one target can pull it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Drawn {
    /// For each voice number, the weight of the measure's own fraction, in
    /// the same units as the targets' weight.
    pub priors: [f64; 5],
    /// A target's ratio to the measure's value is capped at this, and never
    /// read below 0; 0 reads it as it is.
    pub ratio_most: f64,
    /// A target whose ratio lies further than this from the number being
    /// learned counts less, in proportion; 0 counts every target in full.
    pub huber: f64,
}

/// The voice number that a kind of pair is kerned by. The three heights of
/// a mark share one number.
fn voice_number(kind: PairKind) -> usize {
    match kind {
        PairKind::Capitals => 0,
        PairKind::CapitalLower => 1,
        PairKind::Lowercase => 2,
        PairKind::LowerCapital => 3,
        PairKind::MarkLow | PairKind::MarkMid | PairKind::MarkHigh => 4,
    }
}

/// One voice number from its targets, each `(weight, what the measure's
/// own fraction gives, target)`. It is the least-squares fraction, either
/// plain (which needs [`VOICE_FIT_KIND_MIN`] targets) or drawn toward 1 as
/// [`Drawn`] specifies.
fn drawn_number(samples: &[(f64, f64, f64)], drawn: Option<&Drawn>, number: usize) -> f64 {
    let ratio_of = |own: f64, target: f64| {
        let ratio = -target / own;
        match drawn {
            Some(d) if d.ratio_most > 0.0 => ratio.clamp(0.0, d.ratio_most),
            _ => ratio,
        }
    };
    // Σ weight·own²·ratio, Σ weight·own², Σ weight. The first two give the
    // ratio's mean, weighed by how much the measure kerns the pair, which is
    // `−Σ target·own / Σ own²`. The last is how much the targets weigh.
    let sums = |hold: &dyn Fn(f64) -> f64| {
        samples
            .iter()
            .fold((0.0, 0.0, 0.0), |(num, den, n), (w, own, target)| {
                let ratio = ratio_of(*own, *target);
                let w = w * hold(ratio);
                (num + w * own * own * ratio, den + w * own * own, n + w)
            })
    };
    let fitted = match drawn {
        None => {
            let (num, den, n) = sums(&|_| 1.0);
            if n >= VOICE_FIT_KIND_MIN as f64 && den > 0.0 {
                num / den
            } else {
                return 1.0;
            }
        }
        Some(d) => {
            let prior = d.priors[number];
            let mut v = 1.0;
            // A target far from the learned value counts less, which moves
            // the learned value, so a few rounds are needed to settle it.
            for _ in 0..if d.huber > 0.0 { 12 } else { 1 } {
                let (num, den, n) = sums(&|ratio: f64| {
                    let off = (ratio - v).abs();
                    if d.huber > 0.0 && off > d.huber {
                        d.huber / off
                    } else {
                        1.0
                    }
                });
                if n <= 0.0 || den <= 0.0 {
                    return 1.0;
                }
                v = (n * (num / den) + prior) / (n + prior);
            }
            v
        }
    };
    let v = fitted.clamp(
        *crate::model::VOICE_RANGE.start(),
        *crate::model::VOICE_RANGE.end(),
    );
    (v * 100.0).round() / 100.0
}

/// The fit behind both functions. It is either plain least squares per
/// kind, for which a kind needs [`VOICE_FIT_KIND_MIN`] targets (a
/// reference's whole table). Or it is drawn: the same fraction drawn toward
/// 1, as if the measure's own fraction had the weight that [`Drawn`] gives
/// it. The drawn fit learns from the first target on (a person's own hand
/// pairs). Also returns which targets were read: those that the measure
/// pulls at all.
fn fit_voice_drawn(
    base: &KernModel,
    font: &Font,
    targets: &[(String, String, f64)],
    weights: &[f64],
    tightness: Option<f64>,
    drawn: Option<&Drawn>,
) -> Result<(VoiceFit, Vec<bool>)> {
    let base = *base;
    let pairs: Vec<(String, String)> = targets
        .iter()
        .map(|(l, r, _)| (l.clone(), r.clone()))
        .collect();
    let pulls = pull_pairs(&base, font, &pairs, tightness)?;
    // For each voice number, its targets. Each mark's pull is scaled by its
    // height's own fraction, so that the three heights share one number.
    let mut samples: [Vec<(f64, f64, f64)>; 5] = Default::default();
    let mut read = vec![false; targets.len()];
    for (i, ((_, _, target), pull)) in targets.iter().zip(&pulls).enumerate() {
        let Some((kind, pull)) = pull else { continue };
        if *pull <= 0.0 {
            continue;
        }
        let weight = weights.get(i).copied().unwrap_or(1.0);
        // What the measure's own fraction would give; the voice scales this.
        let own = base.share(*kind) * pull;
        samples[voice_number(*kind)].push((weight, own, *target));
        read[i] = true;
    }
    let number = |i: usize| drawn_number(&samples[i], drawn, i);
    let voice = Voice {
        capitals: number(0),
        capital_lower: number(1),
        lowercase: number(2),
        lower_capital: number(3),
        punctuation: number(4),
    };
    let model = base.voiced(&voice);
    let (mut left, mut n) = (0.0, 0usize);
    for ((_, _, target), pull) in targets.iter().zip(&pulls) {
        let ours = pull.map_or(0.0, |(kind, pull)| -model.share(kind) * pull);
        left += (ours - target).abs();
        n += 1;
    }
    Ok((
        VoiceFit {
            voice,
            pairs: read.iter().filter(|r| **r).count(),
            letter_pairs: read.iter().filter(|r| **r).count(),
            text: None,
            residual: if n > 0 {
                (left / n as f64 * 10.0).round() / 10.0
            } else {
                0.0
            },
        },
        read,
    ))
}

/// The kind of situation that a pair is in, for the measure. It covers what
/// the two glyphs are (capital, lowercase, punctuation, figure), which zone
/// they are measured in, which sides count as pockets, and, for a mark, how
/// high it sits. Pairs of one configuration kern alike, so a hand pair on
/// one proposes values for the others (see [`propagate_hand_pair`]). `None`
/// for a pair that the measure never kerns.
pub fn configuration(font: &Font, left: &str, right: &str) -> Result<Option<String>> {
    let m = KernModel::default().in_font(font, None)?;
    let (Some(l), Some(r)) = (representative(font, left), representative(font, right)) else {
        return Ok(None);
    };
    let (Some(lm), Some(rm)) = (
        measured(&m, font, font.glyph(&l)?)?,
        measured(&m, font, font.glyph(&r)?)?,
    ) else {
        return Ok(None);
    };
    Ok(configuration_of(&m, font, &lm, &rm))
}

/// The coarse part of a configuration, from the kinds alone. It is cheap,
/// so a search can narrow the candidates before reading any glyph.
fn kind_key(l: Kind, r: Kind) -> Option<String> {
    if !l.pairs_with(r) || !l.kerned() || !r.kerned() {
        return None;
    }
    let tag = |k: Kind| {
        if k.punctuation {
            "punct"
        } else if k.digit {
            "digit"
        } else if k.upper {
            "cap"
        } else if k.lower {
            "low"
        } else {
            "letter"
        }
    };
    Some(format!("{}·{}", tag(l), tag(r)))
}

fn configuration_of(m: &KernModel, font: &Font, lm: &Measured, rm: &Measured) -> Option<String> {
    let mut key = kind_key(lm.as_left(), rm.as_right())?;
    if lm.as_left().punctuation || rm.as_right().punctuation {
        let mark = if lm.as_left().punctuation { lm } else { rm };
        let centre = (mark.top + mark.bottom) / 2.0;
        let x_height = font.metrics.x_height;
        key.push_str(if centre < 0.3 * x_height {
            " low"
        } else if centre > x_height {
            " high"
        } else {
            " mid"
        });
        return Some(key);
    }
    let capitals = !(lm.as_left().lower || rm.as_right().lower)
        && zone(font, lm.top.min(rm.top)).1 > font.metrics.x_height;
    key.push_str(if capitals { " caps" } else { " x" });
    let rows = pair_rows(m, font, lm, rm, capitals, m.margin);
    let pen = (lm.pen + rm.pen) / 2.0;
    if pocket_weight(m, lm, 0, &rows, pen) > 0.5 {
        key.push_str(" left-pocket");
    }
    if pocket_weight(m, rm, 1, &rows, pen) > 0.5 {
        key.push_str(" right-pocket");
    }
    Some(key)
}

/// A pair of the same configuration as one just set by hand, with its kern
/// now and the kern that the hand pair suggests for it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct KernSuggestion {
    pub left: String,
    pub right: String,
    pub now: f64,
    pub suggested: f64,
}

/// The most suggestions that one hand pair makes.
pub const SUGGESTIONS_MOST: usize = 12;

/// What a hand pair suggests for the pairs of its kind. Say `value` is set
/// on `left`·`right` where the measure gives `p`. Then every other pair of
/// the same configuration that the measure kerned gets `value / p` times its
/// own kern, when that moves it by more than a quarter or 25 units. There
/// are no suggestions when the hand pair disagrees with the measure in sign
/// (that is a different judgement, not a scale), or when the measure leaves
/// the pair alone. Hand pairs never get suggestions. Largest moves come
/// first, at most [`SUGGESTIONS_MOST`]. Candidates are narrowed by kind
/// before any glyph is read, and each glyph is read once.
pub fn propagate_hand_pair(
    font: &Font,
    left: &str,
    right: &str,
    value: f64,
) -> Result<Vec<KernSuggestion>> {
    let (Some(l), Some(r)) = (representative(font, left), representative(font, right)) else {
        return Ok(Vec::new());
    };
    let (model, _, _) = effective_model(font)?;
    let Some(p) = kern_pairs_with(&model, font, &[(l.clone(), r.clone())], None)?[0] else {
        return Ok(Vec::new());
    };
    if p == 0.0 || (p < 0.0) != (value < 0.0) || value == 0.0 {
        return Ok(Vec::new());
    }
    let ratio = value / p;
    let plain = KernModel::default().in_font(font, None)?;
    let kind_of =
        |name: &str, side: usize| font.glyphs.get(name).map(|g| Kind::of_side(font, g, side));
    let (Some(lk), Some(rk)) = (kind_of(&l, 0), kind_of(&r, 1)) else {
        return Ok(Vec::new());
    };
    let Some(coarse) = kind_key(lk, rk) else {
        return Ok(Vec::new());
    };
    let Some(kind) = configuration(font, left, right)? else {
        return Ok(Vec::new());
    };
    // Narrow the candidates by kind first, then read each of their glyphs
    // once.
    let mut candidates: Vec<(String, String, f64, String, String)> = Vec::new();
    for (a, rights) in &font.kerning {
        for (b, q) in rights {
            if (a == left && b == right) || font.kerned_by_hand(a, b) || *q == 0.0 {
                continue;
            }
            let (Some(ar), Some(br)) = (representative(font, a), representative(font, b)) else {
                continue;
            };
            let (Some(ak), Some(bk)) = (kind_of(&ar, 0), kind_of(&br, 1)) else {
                continue;
            };
            if kind_key(ak, bk).as_deref() == Some(coarse.as_str()) {
                candidates.push((a.clone(), b.clone(), *q, ar, br));
            }
        }
    }
    let mut reads: std::collections::HashMap<&str, Option<Measured>> =
        std::collections::HashMap::new();
    for (_, _, _, ar, br) in &candidates {
        for name in [ar.as_str(), br.as_str()] {
            if !reads.contains_key(name) {
                reads.insert(name, measured(&plain, font, font.glyph(name)?)?);
            }
        }
    }
    let mut out = Vec::new();
    for (a, b, q, ar, br) in &candidates {
        let (Some(am), Some(bm)) = (&reads[ar.as_str()], &reads[br.as_str()]) else {
            continue;
        };
        if configuration_of(&plain, font, am, bm).as_deref() != Some(kind.as_str()) {
            continue;
        }
        let suggested = ((q * ratio) / 5.0).round() * 5.0;
        if (suggested - q).abs() > (0.25 * q.abs()).max(25.0) {
            out.push(KernSuggestion {
                left: a.clone(),
                right: b.clone(),
                now: *q,
                suggested,
            });
        }
    }
    out.sort_by(|x, y| {
        (y.suggested - y.now)
            .abs()
            .total_cmp(&(x.suggested - x.now).abs())
    });
    out.truncate(SUGGESTIONS_MOST);
    Ok(out)
}

/// The white that a line of a pair shows the eye: full near the ink, fading
/// with distance, as seen from both letters. Overlap counts as negative
/// white.
fn seen(m: &KernModel, white: f64, pen: f64) -> f64 {
    let (near, falloff) = (m.near * pen, m.falloff * pen);
    let half = white / 2.0;
    let side = if half <= near {
        half
    } else {
        near + falloff * (1.0 - (-(half - near) / falloff).exp())
    };
    2.0 * side
}

/// The band that every glyph is read over: a quarter em past the descender
/// and past the ascender or cap height, so that descenders, serifs and marks
/// are all in it. Returns `(bottom, rows)`. Rows sit half a step off the
/// band's ends, so a flat serif edge is never read edge-on.
fn band(font: &Font) -> (f64, usize) {
    let m = &font.metrics;
    let quarter = f64::from(m.upm) / 4.0;
    let bottom = m.descender.min(0.0) - quarter;
    let top = m.ascender.max(m.cap_height) + quarter;
    (bottom, ((top - bottom) / ROW).ceil() as usize)
}

/// A glyph's side as a shape: where its outermost ink sits on every row of
/// the font's band, minus the side's own nearest point, so that the
/// sidebearing does not count. `right` reads the right side. Empty without
/// an outline. Two glyphs whose sides are the same shape kern the same
/// against any neighbour. A benchmark needs this to tell a reference's
/// omission (it kerns one twin and leaves the other) from the measure's
/// mistake.
pub fn side_shape(font: &Font, glyph: &Glyph, right: bool) -> Result<Vec<Option<f64>>> {
    let band = kern_band(font);
    let Some(profile) = crate::kern_profiles::profile_of(glyph, &band)? else {
        return Ok(Vec::new());
    };
    let [right_side, left_side] = profile.sides(band.rows);
    let side = if right { right_side } else { left_side };
    let least = side.iter().flatten().copied().fold(f64::INFINITY, f64::min);
    Ok(side.into_iter().map(|e| e.map(|e| e - least)).collect())
}

/// The distance between two of the font's straight stems standing side by
/// side, in font units: the rhythm that every depth of the measure is
/// counted in. `None` in a font without a stem letter.
pub fn stem_gap(font: &Font) -> Result<Option<f64>> {
    Ok(KernModel::default()
        .in_font(font, None)?
        .unit
        .map(|unit| unit * STEMS_APART))
}

/// The band in the form that the kept profiles use.
pub(crate) fn kern_band(font: &Font) -> crate::kern_profiles::Band {
    let (bottom, rows) = band(font);
    crate::kern_profiles::Band {
        bottom,
        rows,
        step: ROW,
    }
}

/// Where row `i` is read: a quarter of the way up it, not through its
/// middle. A built font's points sit on whole units, and the band starts on
/// one. So a row through the middle runs through points, where a scan
/// reads the outline wrong (it sees a corner as a crossing). A quarter of
/// the way up lies between units.
fn row_y(bottom: f64, i: usize) -> f64 {
    bottom + ROW * (i as f64 + ROW_AT)
}

/// See [`row_y`].
pub(crate) const ROW_AT: f64 = 0.25;

/// How a script is kerned. The Latin measure is never run where it would
/// break a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Script {
    /// Latin, Cyrillic, Greek and their kin: letters and punctuation kern.
    #[default]
    Kerning,
    /// Han, and every glyph set full width with it (its punctuation, kana).
    /// Each stands on the em and the line is set solid, so it is never
    /// pair-kerned (see [`crate::line_setting`]).
    Han,
    /// Arabic and its relatives: a joined form must never be kerned apart,
    /// so only isolated letters (no joining form) kern, with each other.
    Joining,
    /// Devanagari and Bengali: the headline joins the letters of a word, so
    /// letters are left to their spacing. Punctuation and figures kern as
    /// usual.
    Headline,
    /// Emoji: never.
    Never,
}

impl Script {
    fn of(name: Option<&str>) -> Script {
        match name {
            Some("han") => Script::Han,
            Some("arabic") => Script::Joining,
            Some("devanagari" | "bengali") => Script::Headline,
            Some("emoji") => Script::Never,
            _ => Script::Kerning,
        }
    }
}

/// What a glyph counts as for the kerning policy.
#[derive(Debug, Clone, Copy, Default)]
struct Kind {
    digit: bool,
    /// One of the ten figures of text (0 to 9), or a figure alternate for
    /// text that stands for one of them (see
    /// [`PROPORTIONAL_FIGURE_SUFFIXES`]).
    figure: bool,
    /// A figure of the font's default set where the ten share one advance:
    /// its sidebearings pad it out to the common width (see
    /// [`FigureNorm`]).
    tabular: bool,
    /// A figure of a separate tabular set (`one.tf`): never kerned.
    tabular_alternate: bool,
    lower: bool,
    upper: bool,
    punctuation: bool,
    /// Punctuation kerned by tucking under or over an overhang.
    tucks: bool,
    /// A bracket, a question mark or an exclamation mark (see
    /// [`UPRIGHT_MARKS`]).
    upright_mark: bool,
    /// A question or exclamation mark (see [`SENTENCE_MARKS`]).
    sentence_mark: bool,
    /// A letter of a script (not punctuation, not a figure of text). It is
    /// either a letter by its Unicode properties, or a letter or figure of a
    /// Private Use script that the tool knows (see
    /// [`crate::private_use_scripts`]).
    letter: bool,
    /// A figure of a Private Use script (Tengwar's). It is drawn as the
    /// script's letters are, and kerned as a letter with the figures of its
    /// script. Beside a letter it is a figure, left to its spacing.
    numeral: bool,
    script: Script,
    /// A glyph of the Latin script: its pairs keep only larger kerns (see
    /// [`SMALLEST_LATIN`]).
    latin: bool,
    /// The alphabet that a letter belongs to (`latin`, `greek`, `cyrillic`…,
    /// as [`crate::score::script_of_char`] names it). [`OTHER_ALPHABET`] is
    /// for a letter of none of them: a modifier letter, a phonetic small
    /// letter. `None` for punctuation. Words never set a letter of one
    /// alphabet beside a letter of another, so such pairs are left alone
    /// (see [`Kind::kept_apart`]).
    alphabet: Option<&'static str>,
    /// A combining mark (Thai and Lao vowels and tones, accents): placed
    /// on an anchor, never kerned.
    mark: bool,
    /// A joining form of a letter (`beh.init`): it has a join, and is never
    /// kerned.
    joined: bool,
}

/// The alphabet of a letter that belongs to none that the policy knows (a
/// spacing modifier letter, a phonetic small letter, a halfwidth form). Such
/// a letter pairs with marks of punctuation and with letters like it, never
/// with a letter of a known alphabet.
const OTHER_ALPHABET: &str = "other";

/// A combining mark by its code point: the blocks of diacritics that sit
/// on a letter (U+0300–036F and their extensions and supplement, the marks
/// for symbols, the half marks, the Cyrillic combining marks and titlo).
fn combining(c: char) -> bool {
    matches!(
        u32::from(c),
        0x300..=0x36F
            | 0x483..=0x489
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0x2DE0..=0x2DFF
            | 0xA66F..=0xA67D
            | 0xFE20..=0xFE2F
    )
}

impl Kind {
    /// The glyph's kind where the policy concerns a glyph as a whole (kerned
    /// at all, or never). A ligature of letters is a letter on both sides,
    /// and an alternate is its base on both, so either side gives the kind.
    fn of(font: &Font, glyph: &Glyph) -> Kind {
        Kind::of_side(font, glyph, 0)
    }

    /// The kind of one side of a glyph. `side` 0 is its right side, which
    /// counts when it is the left glyph of a pair; 1 is its left side. This
    /// is the glyph's own kind, except for a glyph without a code point that
    /// stands for another in text (see [`stands_for`]). On each side, a
    /// ligature of letters counts as the letter that stands there: `f_i`
    /// after T is an f, and before a full stop an i. A whole word drawn as
    /// one glyph begins as its first letter and ends as its last. An
    /// alternate (`a.alt`) counts as its base.
    fn of_side(font: &Font, glyph: &Glyph, side: usize) -> Kind {
        let speaks = stands_for(font, glyph, side).unwrap_or(glyph);
        let u = &speaks.unicodes;
        // A glyph set full width (an ideograph, a mark of Han text) counts as
        // Han for the kerning policy, whatever its code points' script.
        let script = if font.full_width(speaks) {
            Script::Han
        } else {
            Script::of(font.script_of_glyph(speaks))
        };
        let alternate = figure_alternate(font, glyph);
        let figure = u.iter().any(|c| c.is_ascii_digit());
        Kind {
            digit: u.iter().any(|c| c.is_numeric()),
            figure,
            // Only the default set has padding: an alternate for text has its
            // own width.
            tabular: figure && alternate.is_none() && figures_tabular(font),
            tabular_alternate: alternate == Some(true),
            lower: u.iter().any(|c| c.is_lowercase()),
            upper: u.iter().any(|c| c.is_uppercase()),
            punctuation: !u.is_empty() && u.iter().all(|c| text_punctuation(*c)),
            tucks: !u.is_empty() && u.iter().all(|c| TUCKING.contains(*c)),
            upright_mark: !u.is_empty() && u.iter().all(|c| upright_mark(*c)),
            sentence_mark: !u.is_empty() && u.iter().all(|c| sentence_mark(*c)),
            letter: u.iter().any(|c| is_letter(*c)),
            numeral: u
                .iter()
                .any(|c| private_use_role(*c) == Some(PrivateUseRole::Figure)),
            script,
            latin: font.script_of_glyph(speaks) == Some("latin"),
            alphabet: (u.iter().any(|c| is_letter(*c)) && script == Script::Kerning)
                .then(|| font.script_of_glyph(speaks).unwrap_or(OTHER_ALPHABET)),
            // A combining mark: the shaper places it beside the letter that
            // it sits on, whether or not the font draws its anchor (an
            // imported font keeps the attachment in its own tables). A
            // drawing with no advance of its own also sits on a neighbour.
            mark: glyph.is_mark()
                || (!u.is_empty()
                    && u.iter().all(|c| {
                        combining(*c) || private_use_role(*c) == Some(PrivateUseRole::Mark)
                    }))
                || (glyph.advance <= 0.0 && !u.is_empty()),
            joined: glyph.shaping.is_some_and(|s| s.join_left || s.join_right)
                || crate::cursive::JoinForm::of_glyph(glyph).is_some(),
        }
    }

    /// Whether the glyph is kerned at all. Letters and text punctuation of a
    /// kerning script are, and so are the letters and punctuation of Han.
    /// The others are not:
    /// - figures are tabular in the fonts that people read, and stay on
    ///   their spacing;
    /// - symbols stay on their spacing too;
    /// - marks sit on anchors;
    /// - a joined form has a join;
    /// - emoji are never kerned.
    fn kerned(self) -> bool {
        self.never_kerned().is_none()
    }

    /// The rule that keeps a glyph of this kind out of kerning altogether;
    /// `None` for a glyph that is kerned (see [`Kind::kerned`]).
    fn never_kerned(self) -> Option<KernPolicy> {
        if self.script == Script::Han {
            return Some(KernPolicy::Ideographs);
        }
        if self.tabular_alternate {
            return Some(KernPolicy::TabularFigure);
        }
        if self.digit && !self.figure {
            return Some(KernPolicy::Figure);
        }
        if self.mark {
            return Some(KernPolicy::CombiningMark);
        }
        if self.joined {
            return Some(KernPolicy::JoinedForm);
        }
        let kerned = match self.script {
            Script::Never => return Some(KernPolicy::Emoji),
            Script::Headline if !self.punctuation => return Some(KernPolicy::HeadlineLetter),
            Script::Headline => true,
            Script::Han | Script::Joining | Script::Kerning => {
                self.punctuation || self.letter || self.figure
            }
        };
        (!kerned).then_some(KernPolicy::Symbol)
    }

    /// The pairs that shipping fonts kern. They exclude:
    /// - two marks of punctuation (a lowercase letter before a capital is
    ///   rare in text, and is kerned by its own fraction; see
    ///   [`PairKind::LowerCapital`]);
    /// - an ideograph or a mark of Han text, which stands on the em grid (see
    ///   [`Kind::never_kerned`]);
    /// - a joining script's letter beside a letter of another script: such
    ///   letters kern only with each other (the gap between scripts belongs
    ///   to layout, not to kerning).
    fn pairs_with(self, right: Kind) -> bool {
        self.left_alone(right).is_none()
    }

    /// The rule that leaves a pair of these kinds unkerned. It is either a
    /// rule that keeps one glyph out of kerning altogether (see
    /// [`Kind::never_kerned`]), or else a rule about the two together (see
    /// [`Kind::kept_apart`]). Every way of requesting a kern goes through
    /// this one policy: the whole-font run, an edit's re-kern, a typed text,
    /// a single pair, an explanation.
    fn left_alone(self, right: Kind) -> Option<KernPolicy> {
        self.never_kerned()
            .or_else(|| right.never_kerned())
            .or_else(|| self.kept_apart(right))
    }

    /// The rule about the two kinds together that leaves this one beside
    /// `right` alone; `None` for a pair that shipping fonts kern.
    fn kept_apart(self, right: Kind) -> Option<KernPolicy> {
        if self.punctuation && right.punctuation {
            return Some(KernPolicy::TwoMarks);
        }
        if (self.figure && right.letter) || (self.letter && right.figure) {
            return Some(KernPolicy::FigureBesideLetter);
        }
        if self.letter && right.letter && self.numeral != right.numeral {
            return Some(KernPolicy::FigureBesideLetter);
        }
        let a_mark = self.punctuation || right.punctuation;
        match (self.script, right.script) {
            (Script::Joining, Script::Joining) => None,
            (Script::Joining, _) | (_, Script::Joining) => {
                (!a_mark).then_some(KernPolicy::AcrossScripts)
            }
            (Script::Headline, _) | (_, Script::Headline) => {
                (!a_mark).then_some(KernPolicy::HeadlineLetter)
            }
            // Two letters of two alphabets (Latin beside Greek, Cyrillic
            // beside Latin): words never set them side by side.
            _ => match (self.alphabet, right.alphabet) {
                (Some(a), Some(b)) if a != b => Some(KernPolicy::AcrossScripts),
                _ => None,
            },
        }
    }
}

/// Whether the font's ten figures of text share one advance, as tabular
/// figures do: at least two of them, all within half a unit.
fn figures_tabular(font: &Font) -> bool {
    let mut advances = FIGURE_NAMES
        .iter()
        .filter_map(|n| font.glyphs.get(*n))
        .filter(|g| g.unicodes.iter().any(|c| c.is_ascii_digit()))
        .map(|g| g.advance);
    let Some(first) = advances.next() else {
        return false;
    };
    let mut count = 1;
    for advance in advances {
        if (advance - first).abs() > 0.5 {
            return false;
        }
        count += 1;
    }
    count >= 2
}

/// What kind of figure alternate a glyph without a code point is:
/// - `Some(true)` for one of a separate tabular set (`one.tf`, see
///   [`TABULAR_FIGURE_SUFFIXES`]);
/// - `Some(false)` for a figure for text with its own width (`one.pnum`, see
///   [`PROPORTIONAL_FIGURE_SUFFIXES`]);
/// - `None` for any other glyph, and for an alternate of a figure that is
///   neither (a superior, a numerator).
fn figure_alternate(font: &Font, glyph: &Glyph) -> Option<bool> {
    if !glyph.unicodes.is_empty() {
        return None;
    }
    let (base, suffix) = glyph.name.split_once('.')?;
    let base = font.glyphs.get(base)?;
    if !base.unicodes.iter().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let first = suffix.split('.').next().unwrap_or(suffix);
    if TABULAR_FIGURE_SUFFIXES.contains(&first) {
        Some(true)
    } else if PROPORTIONAL_FIGURE_SUFFIXES.contains(&first) {
        Some(false)
    } else {
        None
    }
}

/// For a font whose default figures are tabular and have some kerned pairs,
/// where `glyph` is the first figure (0 to 9) in such a pair: how many pairs
/// there are, and the first of them with its kern. The review reports it
/// once, on that figure: a column of figures that holds the pair shifts by
/// its kern.
pub(crate) fn tabular_figures_kerned(
    font: &Font,
    glyph: &Glyph,
) -> Option<(usize, String, String, f64)> {
    if !glyph.unicodes.iter().any(|c| c.is_ascii_digit()) || !figures_tabular(font) {
        return None;
    }
    let figures: Vec<&Glyph> = FIGURE_NAMES
        .iter()
        .filter_map(|n| font.glyphs.get(*n))
        .filter(|g| g.unicodes.iter().any(|c| c.is_ascii_digit()))
        .collect();
    let mut kerned: Vec<(&str, &str, f64)> = Vec::new();
    for l in &figures {
        for r in &figures {
            let value = crate::layout::kern_value(font, &l.name, &r.name);
            if value != 0.0 {
                kerned.push((&l.name, &r.name, value));
            }
        }
    }
    let (left, right, value) = *kerned.first()?;
    let first = figures
        .iter()
        .find(|g| kerned.iter().any(|(l, r, _)| *l == g.name || *r == g.name))?;
    (first.name == glyph.name).then(|| (kerned.len(), left.to_owned(), right.to_owned(), value))
}

/// The glyph that one side of `glyph` stands for in text, where `glyph` has
/// no code point of its own; `None` for a glyph that stands for itself.
///
/// A ligature of letters stands for its last letter on its right side
/// (`side` 0) and its first on its left (1). A part may itself be a
/// ligature of letters (`f_f_i` of `f_f` and `i`). A ligature with a part
/// that is not a letter (an arrow drawn from a hyphen and a greater-than
/// sign) stays a symbol.
///
/// An alternate (`a.alt`, `a.sc`, `period.ss01`: a name with a suffix after
/// its first dot) stands for its base on both sides. This applies where the
/// font draws the base under a code point, and the base is a letter or a
/// mark of text punctuation. The alternate is read by its own shape and
/// classed by its own sides. Only its kind and script come from the base,
/// so text set with the alternate is kerned as text set with the base is.
/// An alternate of a figure or a symbol, or of a base that the font does
/// not have, stays what it was. An alternate of a ligature of letters
/// stands for what the ligature stands for.
fn stands_for<'a>(font: &'a Font, glyph: &'a Glyph, side: usize) -> Option<&'a Glyph> {
    fn letters<'a>(font: &'a Font, glyph: &'a Glyph, depth: u8, out: &mut Vec<&'a Glyph>) -> bool {
        if glyph.unicodes.iter().any(|c| is_letter(*c)) {
            out.push(glyph);
            return true;
        }
        if !glyph.unicodes.is_empty() || glyph.ligature_of.is_empty() || depth == 0 {
            return false;
        }
        glyph.ligature_of.iter().all(|part| {
            font.glyphs
                .get(part)
                .is_some_and(|part| letters(font, part, depth - 1, out))
        })
    }
    if !glyph.unicodes.is_empty() {
        return None;
    }
    if !glyph.ligature_of.is_empty() {
        let mut parts = Vec::new();
        if !letters(font, glyph, 4, &mut parts) {
            return None;
        }
        return if side == 0 {
            parts.last().copied()
        } else {
            parts.first().copied()
        };
    }
    let (base, _) = glyph.name.split_once('.')?;
    let base = font.glyphs.get(base)?;
    if base.unicodes.is_empty() {
        return if base.ligature_of.is_empty() {
            None
        } else {
            stands_for(font, base, side)
        };
    }
    let kerned = base.unicodes.iter().any(|c| is_letter(*c))
        || base.unicodes.iter().all(|c| text_punctuation(*c))
        || figure_alternate(font, glyph) == Some(false);
    kerned.then_some(base)
}

/// The name of the glyph that one side of `glyph` is kerned as, where
/// `glyph` is a ligature of letters or an alternate (see [`stands_for`]).
/// Used in an explanation.
pub(crate) fn stands_as(font: &Font, glyph: &Glyph, side: usize) -> Option<String> {
    stands_for(font, glyph, side).map(|as_glyph| as_glyph.name.clone())
}

/// Whether a glyph counts as a mark of text punctuation for the kerning
/// policy.
pub(crate) fn is_text_punctuation(font: &Font, glyph: &Glyph) -> bool {
    Kind::of(font, glyph).punctuation
}

/// Whether `kern auto` kerns the glyph at all (see [`Kind::kerned`]). The
/// Kerning Check asks this before it queues a pair.
pub(crate) fn is_kerned(font: &Font, glyph: &Glyph) -> bool {
    !glyph.outline.is_empty() && Kind::of(font, glyph).kerned()
}

/// One glyph read once for kerning.
pub(crate) struct Measured {
    /// The unit that the side is read in (see [`KernModel::in_font`]).
    pen: f64,
    top: f64,
    bottom: f64,
    /// `[right side, left side]`: the kind of each side (see
    /// [`Kind::of_side`]); the same twice for all but a ligature of letters.
    kinds: [Kind; 2],
    /// `[right, left]`: the distance from the advance edge to the outermost
    /// ink on each row of the band; `None` where there is no ink. These are
    /// the outline's own edges, which clearance and tucking are measured by.
    edges: [Vec<Option<f64>>; 2],
    /// The same edges in the letter's own frame. In an italic, each row is
    /// measured from the advance edge, slanted as the letters slant (see
    /// [`leaned`]). In an upright font, these are the edges themselves. A
    /// side's extreme, its white and its slack are read from these.
    leaned: [Vec<Option<f64>>; 2],
    /// `[x-height zone, capital zone]` × `[right, left]`: the white that the
    /// side shows on each row of the band (see [`side_white`]).
    white: [[Vec<f64>; 2]; 2],
    /// The same, read as a pocket: [`POCKET_DEPTH`] deep instead of
    /// [`OPEN_DEPTH`], for the side of a pair that the other letter tucks
    /// into.
    pocket: [[Vec<f64>; 2]; 2],
    /// The same, read [`AREA_DEPTH`] deep: the pair's white as an area with
    /// a depth limit (see `white_area`).
    deep: [[Vec<f64>; 2]; 2],
    /// `[right, left]`: how far out the outermost ink sits from the advance
    /// edge, so that a row's ink deeper than the open depth counts as no
    /// near ink.
    outermost: [f64; 2],
    /// `[right, left]`: the body's edge on each row, as slack reads it. It is
    /// the distance from the advance edge to the ink, with a serifed stem
    /// read as its stem (see `serifed_stem`); infinite where there is no ink.
    body: [Vec<f64>; 2],
    /// `[right, left]`: the least of `body`, which is where the side's
    /// extreme is.
    body_least: [f64; 2],
    /// `[right, left]`: one number for everything that a pair reads of the
    /// side (see [`side_key`]). Two sides with the same number read the
    /// same, and the numbers of a pair are stored by this key (see
    /// `kern_pairs`).
    keys: [u64; 2],
    /// `[right, left]`: the rows of `edges` with ink, the one nearest the
    /// advance edge first, and the least of `edges`. So the clearance reads
    /// the rows that can bind first, and stops where no later row can (see
    /// [`tightest_kern`]). It is derived from `edges`, so it is not part of
    /// the key.
    nearest_first: [Vec<u32>; 2],
    edge_least: [f64; 2],
}

/// The rows of a side with ink, the one nearest the advance edge first.
fn nearest_first(edges: &[Option<f64>]) -> Vec<u32> {
    let mut rows: Vec<(f64, u32)> = edges
        .iter()
        .enumerate()
        .filter_map(|(i, e)| Some(((*e)?, u32::try_from(i).ok()?)))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    rows.into_iter().map(|(_, i)| i).collect()
}

/// One number for everything that a pair reads of one side of a reading:
/// the kinds, the unit, the reach, and every row of its edges, its white and
/// its body. It is made from the reading itself. So whatever a reading
/// comes to depend on, a side that reads differently has another number.
fn side_key(read: &Measured, side: usize) -> u64 {
    let mut mix = crate::kern_pairs::Mix::default();
    mix.text(&format!("{:?}{:?}", read.kinds[0], read.kinds[1]));
    for number in [
        read.pen,
        read.top,
        read.bottom,
        read.outermost[side],
        read.body_least[side],
    ] {
        mix.number(number);
    }
    for edges in [&read.edges[side], &read.leaned[side]] {
        mix.word(edges.len() as u64);
        for edge in edges {
            mix.number(edge.unwrap_or(f64::NAN));
        }
    }
    for rows in [
        &read.white[0][side],
        &read.white[1][side],
        &read.pocket[0][side],
        &read.pocket[1][side],
        &read.deep[0][side],
        &read.deep[1][side],
        &read.body[side],
    ] {
        mix.word(rows.len() as u64);
        for number in rows {
            mix.number(*number);
        }
    }
    mix.finish()
}

impl Measured {
    /// The kind of the glyph as the left glyph of a pair: its right side's
    /// kind.
    fn as_left(&self) -> Kind {
        self.kinds[0]
    }

    /// The kind of the glyph as the right glyph of a pair: its left side's
    /// kind.
    fn as_right(&self) -> Kind {
        self.kinds[1]
    }
}

/// The white that a side shows on each row: the nearest ink through a cone
/// of slope [`CONE`]. It is capped at `depth` pens past the outermost ink
/// (the open slope's [`OPEN_DEPTH`], or a pocket's [`POCKET_DEPTH`]). For an
/// open side, it reaches as deep as the letter's own `counter` beside it
/// (see [`COUNTER_DEPTH`]). Where the row lies in a concavity closed above
/// and below within the zone `(zone_from, zone_to)` (rows), the cap is
/// [`NOTCH_DEPTH`]. A `counter` of 0 reads the pocket depth unchanged.
fn side_white(
    m: &KernModel,
    edges: &[Option<f64>],
    outermost: f64,
    pen: f64,
    depth: f64,
    counter: f64,
    (zone_from, zone_to): (usize, usize),
) -> Vec<f64> {
    let own = (m.counter_depth * counter).min(COUNTER_CAP * pen);
    let open = outermost + (depth * pen).max(own);
    let notch = outermost + m.notch_depth * pen;
    let deeper = pen * 0.25;
    let n = edges.len();
    // The nearest ink before and after each row inside the zone, so that
    // "closed above and below" is one comparison per row.
    let nearest = |range: &mut dyn Iterator<Item = usize>| -> Vec<f64> {
        let mut out = vec![f64::INFINITY; n];
        let mut least = f64::INFINITY;
        for i in range {
            out[i] = least;
            if let Some(e) = edges[i] {
                least = least.min(e);
            }
        }
        out
    };
    let zone_to = zone_to.min(n.saturating_sub(1));
    let before = nearest(&mut (zone_from..=zone_to));
    let after = nearest(&mut (zone_from..=zone_to).rev());
    // The nearest ink through the cone is the lower envelope of a cone that
    // stands on every row's edge: one sweep up and one sweep down.
    let step = m.cone * ROW;
    let mut through: Vec<f64> = edges.iter().map(|e| e.unwrap_or(f64::INFINITY)).collect();
    for i in 1..n {
        through[i] = through[i].min(through[i - 1] + step);
    }
    for i in (0..n.saturating_sub(1)).rev() {
        through[i] = through[i].min(through[i + 1] + step);
    }
    (0..n)
        .map(|i| {
            let mut cap = open;
            if let Some(g) = edges[i]
                && (zone_from..=zone_to).contains(&i)
                && before[i] < g - deeper
                && after[i] < g - deeper
            {
                cap = cap.min(notch);
            }
            through[i].min(cap)
        })
        .collect()
}

/// The first and last band rows inside the x-height zone and inside the
/// capital zone.
fn zone_rows(font: &Font, bottom: f64, rows: usize) -> [(usize, usize); 2] {
    let m = &font.metrics;
    let within = |top: f64| {
        let first = (0..rows).find(|i| row_y(bottom, *i) >= 0.0).unwrap_or(0);
        let last = (0..rows)
            .rev()
            .find(|i| row_y(bottom, *i) <= top)
            .unwrap_or(first);
        (first, last.max(first))
    };
    [within(m.x_height), within(m.cap_height)]
}

/// The edges that the white is read from: the outline's, or, with a blur
/// set, the edges that the eye sees. Then a notch narrower than the blur
/// fills in, and an apex rounds off.
fn eye_edges(
    m: &KernModel,
    glyph: &Glyph,
    pen: f64,
    bottom: f64,
    rows: usize,
    raw: &[Vec<Option<f64>>; 2],
) -> Result<[Vec<Option<f64>>; 2]> {
    if m.blur <= 0.0 {
        return Ok(raw.clone());
    }
    let path = outline(glyph)?;
    let ys: Vec<f64> = (0..rows).map(|i| row_y(bottom, i)).collect();
    Ok(
        match crate::blurred_edges::blurred_edges(&path, glyph.advance, &ys, m.blur * pen) {
            Some(e) => [e.right, e.left],
            None => raw.clone(),
        },
    )
}

/// A glyph's two sides (`[right, left]`, row by row) in an italic's own
/// frame. An italic shifts every row by its height. Read upright, two
/// parallel slanted stems show their extremes at opposite ends (the top of
/// one, the foot of the other), with a slack between them that no eye sees.
/// A full stop after a slanted stem seems to have room under it. So each
/// row's edge is measured from the advance edge, slanted as the letters
/// slant (`lean` is the tangent of the angle). The slant is about `middle`,
/// the height that [`crate::model::Metrics::slant`] slants a drawing about.
/// The gap between two glyphs on a row is the same in both frames; only the
/// position of each side's extreme changes.
fn leaned(
    sides: &[Vec<Option<f64>>; 2],
    lean: f64,
    bottom: f64,
    middle: f64,
) -> [Vec<Option<f64>>; 2] {
    let shift = |i: usize| lean * (row_y(bottom, i) - middle);
    let side = |edges: &[Option<f64>], sign: f64| -> Vec<Option<f64>> {
        edges
            .iter()
            .enumerate()
            .map(|(i, e)| e.map(|e| e + sign * shift(i)))
            .collect()
    };
    [side(&sides[0], 1.0), side(&sides[1], -1.0)]
}

/// The stem that a side is, when it is one: the edge on the middle row of
/// those with ink. It is a stem when three rows in five lie within
/// [`STEM_STRAIGHT`] units of it, and what sticks out of it reaches no
/// further than `reach` (a serif's length). `None` for any other side: a
/// bowl, a diagonal, a stem with an arm or a bar, or a stem with nothing
/// sticking out of it.
fn serifed_stem(edges: &[Option<f64>], unit: f64, reach: f64) -> Option<f64> {
    let mut inked: Vec<f64> = edges.iter().flatten().copied().collect();
    if inked.is_empty() || reach <= 0.0 {
        return None;
    }
    inked.sort_by(f64::total_cmp);
    let stem = inked[inked.len() / 2];
    let on_stem = inked
        .iter()
        .filter(|e| (**e - stem).abs() <= STEM_STRAIGHT * unit)
        .count();
    let out = stem - inked[0];
    (on_stem * 5 >= inked.len() * 3 && out > 0.0 && out <= reach).then_some(stem)
}

pub(crate) fn measured(m: &KernModel, font: &Font, glyph: &Glyph) -> Result<Option<Measured>> {
    // Where the ink sits on every row is read off the outline once per
    // outline and stored (see `kern_profiles`). The rest is arithmetic on it.
    let Some(profile) = crate::kern_profiles::profile_of(glyph, &kern_band(font))? else {
        return Ok(None);
    };
    let pen = m.unit.unwrap_or_else(|| font.pen_of(glyph).width);
    let (bottom, rows) = band(font);
    let [x0, y0, x1, y1] = profile.bbox;
    let raw = profile.sides(rows);
    let outermost = [glyph.advance - x1, x0];
    let zones = zone_rows(font, bottom, rows);
    let kinds = [Kind::of_side(font, glyph, 0), Kind::of_side(font, glyph, 1)];
    let eye = eye_edges(m, glyph, pen, bottom, rows, &raw)?;
    // An italic's sides are read in its own slanted frame; clearance stays
    // in the plane, on `raw`.
    let lean = (-font.metrics.italic_angle).to_radians().tan();
    let (sides, eye, outermost) = if lean == 0.0 {
        (raw.clone(), eye, outermost)
    } else {
        let middle = font.metrics.x_height / 2.0;
        let sides = leaned(&raw, lean, bottom, middle);
        let outermost = [0, 1].map(|side| {
            sides[side]
                .iter()
                .flatten()
                .copied()
                .fold(f64::INFINITY, f64::min)
        });
        (sides, leaned(&eye, lean, bottom, middle), outermost)
    };
    // The body: each side as the slack reads it. A side that is a straight
    // stem on most of its rows is read as that stem, without the small parts
    // that stick out of it (a serif, a short tail). A bowl does not tuck in
    // between a stem's serifs, so serifs make no slack. Ink that sticks out
    // further than a serif reaches is an arm or a bar, and it stays. So does
    // every side that is not a stem. The white that the eye sees is still
    // read off every edge.
    // A mark of punctuation is all body: a hyphen is not a serif.
    let mark = kinds[0].punctuation;
    let body = [0, 1].map(|side| {
        let stem = if mark {
            None
        } else {
            let serif = m.serif[usize::from(kinds[side].upper && !kinds[side].lower)];
            serifed_stem(&sides[side], pen, m.serif_reach * serif)
        };
        let mut b: Vec<f64> = sides[side]
            .iter()
            .map(|e| match (e, stem) {
                (Some(e), Some(stem)) => e.max(stem),
                (Some(e), None) => *e,
                (None, _) => f64::INFINITY,
            })
            .collect();
        if m.slack_cone > 0.0 {
            let step = m.slack_cone * ROW;
            for i in 1..b.len() {
                b[i] = b[i].min(b[i - 1] + step);
            }
            for i in (0..b.len().saturating_sub(1)).rev() {
                b[i] = b[i].min(b[i + 1] + step);
            }
        }
        b
    });
    let body_least = [0, 1].map(|side| body[side].iter().copied().fold(f64::INFINITY, f64::min));
    let counter = profile.counter;
    let white = zones.map(|zone| {
        [
            side_white(
                m,
                &eye[0],
                outermost[0],
                pen,
                m.open_depth,
                counter[0],
                zone,
            ),
            side_white(
                m,
                &eye[1],
                outermost[1],
                pen,
                m.open_depth,
                counter[1],
                zone,
            ),
        ]
    });
    let pocket = zones.map(|zone| {
        [
            side_white(m, &eye[0], outermost[0], pen, m.pocket_depth, 0.0, zone),
            side_white(m, &eye[1], outermost[1], pen, m.pocket_depth, 0.0, zone),
        ]
    });
    let deep = zones.map(|zone| {
        [
            side_white(m, &eye[0], outermost[0], pen, m.area_depth, 0.0, zone),
            side_white(m, &eye[1], outermost[1], pen, m.area_depth, 0.0, zone),
        ]
    });
    let [right, left] = raw;
    let nearest = [nearest_first(&right), nearest_first(&left)];
    let edge_least = [&right, &left].map(|edges| {
        edges
            .iter()
            .flatten()
            .copied()
            .fold(f64::INFINITY, f64::min)
    });
    let mut read = Measured {
        pen,
        top: y1,
        bottom: y0,
        kinds,
        edges: [right, left],
        leaned: sides,
        white,
        pocket,
        deep,
        outermost,
        body,
        body_least,
        keys: [0; 2],
        nearest_first: nearest,
        edge_least,
    };
    read.keys = [side_key(&read, 0), side_key(&read, 1)];
    Ok(Some(read))
}

/// How much of a pocket a side is, for the rows that a pair is measured on.
/// It is none below [`POCKET_FROM`] of them without near ink, and whole from
/// [`POCKET_SHARE`], with values in between for fractions in between.
fn pocket_weight(m: &KernModel, g: &Measured, side: usize, rows: &[(usize, f64)], pen: f64) -> f64 {
    if rows.is_empty() {
        return 0.0;
    }
    let deep = g.outermost[side] + m.open_depth * pen;
    let far = rows
        .iter()
        .filter(|(i, _)| g.leaned[side][*i].is_none_or(|e| e > deep))
        .count();
    let share = far as f64 / rows.len() as f64;
    if m.pocket_from >= m.pocket_share {
        return if share >= m.pocket_share { 1.0 } else { 0.0 };
    }
    ((share - m.pocket_from) / (m.pocket_share - m.pocket_from)).clamp(0.0, 1.0)
}

/// The rows that a pair is measured on, with their weights: the rows inside
/// the zone where both glyphs have ink (widened by `margin` pens). Rows
/// above the x-height weigh [`UPPER_WEIGHT`].
fn pair_rows(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
    capitals: bool,
    margin: f64,
) -> Vec<(usize, f64)> {
    let (bottom, rows) = band(font);
    let metrics = &font.metrics;
    let top = if capitals {
        metrics.cap_height
    } else {
        metrics.x_height
    };
    let pen = (left.pen + right.pen) / 2.0;
    let from = (left.bottom.max(right.bottom) - margin * pen).max(0.0);
    let to = (left.top.min(right.top) + margin * pen).min(top);
    (0..rows)
        .filter_map(|i| {
            let y = row_y(bottom, i);
            (from..=to).contains(&y).then_some((
                i,
                if y > metrics.x_height {
                    m.upper_weight
                } else {
                    1.0
                },
            ))
        })
        .collect()
}

/// The white that a pair shows over `rows` with `kern` applied: the weighted
/// mean of what each row shows. The stems' target is read with this (their
/// white is the same on every row, so the mean equals every percentile).
fn pair_white(
    m: &KernModel,
    l: &[f64],
    r: &[f64],
    rows: &[(usize, f64)],
    kern: f64,
    pen: f64,
) -> f64 {
    let (sum, weight) = PairRows::new(m, l, r, rows, pen, None)
        .distribution(m, kern, pen)
        .into_iter()
        .fold((0.0, 0.0), |(s, w), (seen, weight)| {
            (s + seen * weight, w + weight)
        });
    sum / weight.max(f64::MIN_POSITIVE)
}

/// The measured rows of a pair, prepared once for every kern tried on it:
/// the part that a kern does not change. A kern moves every row's white
/// alike, and what the eye sees of a white (`seen`) grows with it. So the
/// rows stay in the order of their white at any kern. Kept in that order,
/// the distribution at a kern can be read off in one pass. Solving a pair's
/// kern reads its distribution some eighty times, and sorting it each time
/// was most of the cost of kerning.
///
/// `enclosure` is one factor per measured row: how much of the row's white
/// counts (1 = enclosed white, less = open white, see [`OPEN_DISCOUNT`]).
/// `None` reads every row in full, as the stems' target must.
struct PairRows {
    /// Each measured row's white as the measure holds it, its weight, and
    /// its place among the measured rows. Sorted by the white, then by the
    /// row.
    rows: Vec<(f64, f64, u32)>,
}

impl PairRows {
    fn new(
        m: &KernModel,
        l: &[f64],
        r: &[f64],
        rows: &[(usize, f64)],
        pen: f64,
        enclosure: Option<&[f64]>,
    ) -> Self {
        // With a close weight, the rows nearest to touching count most: the eye
        // focuses on the closest approach when it lies on a line.
        let least = if m.close_weight > 0.0 {
            rows.iter()
                .map(|(i, _)| l[*i] + r[*i])
                .fold(f64::INFINITY, f64::min)
        } else {
            0.0
        };
        let mut held_rows: Vec<(f64, f64, u32)> = rows
            .iter()
            .enumerate()
            .map(|(idx, (i, weight))| {
                let white = l[*i] + r[*i];
                // Open white counts less: the row's white is read as that
                // fraction of itself, while the close weight still reads the
                // true gap.
                let held = white * enclosure.map_or(1.0, |e| e[idx]);
                let weight = if m.close_weight > 0.0 {
                    weight * (-m.close_weight * ((white - least) / pen).max(0.0)).exp()
                } else {
                    *weight
                };
                (held, weight, idx as u32)
            })
            .collect();
        held_rows.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
        PairRows { rows: held_rows }
    }

    /// The white that each measured row of the pair shows with `kern`
    /// applied, as `(seen, weight)`. It is sorted by seen, and rows with
    /// equal seen values are in row order. This is the distribution over the
    /// height that the measure uses for the pair. The near point (a low
    /// percentile) is a floor; the median-to-p75 is the objective.
    fn distribution(&self, m: &KernModel, kern: f64, pen: f64) -> Vec<(f64, f64)> {
        let mut seen_rows: Vec<(f64, f64, u32)> = self
            .rows
            .iter()
            .map(|(held, weight, row)| (seen(m, held + kern, pen), *weight, *row))
            .collect();
        // Already in order, except for two whites that `seen` rounds onto
        // one value out of row order. The sort finds the run already in
        // order and leaves it, and fixes such a pair where there is one.
        seen_rows.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
        seen_rows
            .into_iter()
            .map(|(seen, weight, _)| (seen, weight))
            .collect()
    }
}

/// The `p`th weighted percentile of a distribution sorted by value.
fn percentile(rows: &[(f64, f64)], p: f64) -> f64 {
    let total: f64 = rows.iter().map(|(_, weight)| *weight).sum();
    let target = p * total;
    let mut carried = 0.0;
    for (value, weight) in rows {
        carried += *weight;
        if carried >= target {
            return *value;
        }
    }
    rows.last().map_or(0.0, |(value, _)| *value)
}

/// The weighted mean of the rows between `lo` and `hi` of the distribution.
fn band_mean(rows: &[(f64, f64)], lo: f64, hi: f64) -> f64 {
    let total: f64 = rows.iter().map(|(_, weight)| *weight).sum();
    let (lo, hi) = (lo * total, hi * total);
    let (mut sum, mut carried) = (0.0, 0.0);
    for (value, weight) in rows {
        let start = carried;
        let end = carried + *weight;
        let overlap = (end.min(hi) - start.max(lo)).max(0.0);
        sum += overlap * value;
        carried = end;
    }
    sum / (hi - lo).max(f64::MIN_POSITIVE)
}

/// The rule of the kerning policy that leaves a glyph or a pair alone: what
/// shipping fonts never kern, whatever the shapes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KernPolicy {
    /// A glyph with no outline: there is nothing to measure.
    NoOutline,
    /// A numeral that is not one of the ten figures of text (a superior, a
    /// fraction, a numeral of another script): it keeps its spacing.
    Figure,
    /// A figure of a tabular set keeps its width, so that the columns that it
    /// sets line up. This always applies to a figure of a separate set
    /// (`one.tf`). It applies to one of a font's default figures, where they
    /// are tabular, beside a mark.
    TabularFigure,
    /// A figure beside a letter: shipping fonts leave the pair to its
    /// spacing (a figure belongs among figures and marks).
    FigureBesideLetter,
    /// A combining mark: it sits on an anchor.
    CombiningMark,
    /// A joined form of a letter: it has a join that a kern would break.
    JoinedForm,
    /// An emoji.
    Emoji,
    /// Neither a letter nor a mark of text punctuation: a symbol stays on
    /// its spacing.
    Symbol,
    /// A letter of a script whose headline joins its letters (Devanagari):
    /// left to its spacing; only punctuation beside it is kerned.
    HeadlineLetter,
    /// Two marks of punctuation.
    TwoMarks,
    /// An ideograph or a mark of Han text: set full width on the em, and
    /// the line set solid (see [`crate::line_setting`]).
    Ideographs,
    /// Glyphs of two scripts, one of which never kerns across scripts: the
    /// gap between scripts belongs to the layout, not to kerning.
    AcrossScripts,
    /// A mark of punctuation that does not tuck under or over a letter.
    MarkDoesNotTuck,
}

/// What decided the kern the measure gives a pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KernDecision {
    /// The kerning policy leaves the pair alone (see [`KernPolicy`]).
    NeverKerned,
    /// The two extremes face each other: there is no room to close up in.
    NoSlack,
    /// There is slack, but less than the pair needs before it closes up at
    /// all (`slack_needed`, the gate): too little to kern.
    SlackUnderGate,
    /// There is slack, and the pair shows no more white than two stems do.
    WhiteNoGreater,
    /// The font's voice gives this kind of pair a fraction of 0.
    NoShare,
    /// The kern that the pair wants would bring ink nearer than the stems'
    /// own nearest approach allows. The pair gets what the clearance leaves,
    /// which may be too small to keep.
    HeldByClearance,
    /// Unkerned, the ink overlaps or almost touches, so the pair is pushed
    /// apart.
    PushedApart,
    /// The kern that the pair wants is under the smallest kern worth keeping.
    UnderDeadband,
    /// The kern that the pair wants (or what the clearance leaves of it) is
    /// under the smallest kern worth keeping. But it is over the fraction of
    /// the smallest above which a kern is kept in reduced form (see
    /// [`SHRINK_FROM`]). The kern is kept, reduced toward 0 by how far it
    /// falls short. So a pair that wants a little less than the smallest is
    /// not left at 0 beside one that wants a little more.
    ShrunkUnderDeadband,
    /// Two figures of a tabular set that keep their common width: only two
    /// figures padded beyond the figures' own spacing close up.
    KeepsItsWidth,
    /// Kerned by its fraction of the pull.
    KernedAsWanted,
}

/// Every step that the measure went through to decide one pair's kern, in
/// font units. `kern_between` reads its kern from here, so an explanation
/// built on this cannot contradict the kerning. A number is `None` where the
/// decision never reached it.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct KernReasons {
    /// What decided the kern.
    pub decided: KernDecision,
    /// The rule that leaves the pair alone, when the policy decided.
    pub policy: Option<KernPolicy>,
    /// The kind of pair, whose fraction of the pull it is kerned by.
    pub kind: Option<PairKind>,
    /// How far the right glyph can come in before the two extremes meet.
    pub slack: Option<f64>,
    /// The least slack two letters must have to be kerned at all.
    pub slack_needed: Option<f64>,
    /// What the white calls for: the kern that would show the eye as much
    /// white as two of the font's stems show. Negative for an open pair. It
    /// is read for an explanation even where the slack already decided.
    /// Marks of punctuation are kerned by their slack alone.
    pub white: Option<f64>,
    /// The near point of the pair's white, unkerned: its 10th percentile
    /// over the height. A floor, not an objective: the kern never crowds
    /// it past [`NEAR_FLOOR`] of the stems' white.
    pub near: Option<f64>,
    /// The open part of the pair's white, unkerned: the mean of the rows
    /// between the median and the 75th percentile. The kern optimises this.
    pub open: Option<f64>,
    /// The floor the near point keeps, in the same units as `near` and
    /// `open`.
    pub near_floor: Option<f64>,
    /// The pair's white as an area with a depth limit, unkerned. It is the
    /// mean, over the measured rows, of the white between the two letters,
    /// with each side read at most `depth` deep (see [`AREA_DEPTH`]), in font
    /// units. Where it is well above `open`, the pair has a hole that the
    /// capped reading does not show (under Р's bowl before П).
    pub white_area: Option<f64>,
    /// How deep each side was read for `white_area`, in font units.
    pub depth: Option<f64>,
    /// What draws the pair together before any designer's policy. For two
    /// letters, it is the geometric mean of the slack and what the white
    /// calls for. For a mark, it is the mark's slack.
    pub pull: Option<f64>,
    /// The fraction of the pull that this kind of pair is kerned by, in the
    /// voice that the measure ran in.
    pub share: Option<f64>,
    /// The kern that the pair wants: the fraction of the pull, as a kern.
    pub wanted: Option<f64>,
    /// How far apart ink is kept: a fraction of the stems' own nearest
    /// approach.
    pub clearance: Option<f64>,
    /// The tightest kern that keeps the clearance everywhere, in any
    /// direction; `None` when no ink of the two comes within its reach.
    pub tightest: Option<f64>,
    /// Ink nearer than this, unkerned, is touching and is pushed apart.
    pub touch: Option<f64>,
    /// The kern that takes touching ink apart, where it touches.
    pub pushed: Option<f64>,
    /// The smallest kern worth keeping.
    pub smallest: Option<f64>,
    /// Where a figure of a tabular set stands in the pair: the white that its
    /// common width gives it beyond the figures' own spacing, on the side
    /// that faces the other glyph (both figures' white together, in a pair
    /// of two figures). A fraction of it is closed (see [`FIGURE_PADDING`]),
    /// and a column of figures that holds the pair shifts by as much.
    pub padding: Option<f64>,
    /// Whether the kern was cut to the range kerns are kept in (three
    /// tenths of the em in, a tenth out).
    pub limited: bool,
    /// The kern that the measure gives; `None` for a pair that it leaves
    /// alone.
    pub kern: Option<f64>,
}

impl KernReasons {
    /// A pair for which nothing was read yet.
    fn unread() -> KernReasons {
        KernReasons {
            decided: KernDecision::UnderDeadband,
            policy: None,
            kind: None,
            slack: None,
            slack_needed: None,
            white: None,
            near: None,
            open: None,
            near_floor: None,
            white_area: None,
            depth: None,
            pull: None,
            share: None,
            wanted: None,
            clearance: None,
            tightest: None,
            touch: None,
            pushed: None,
            smallest: None,
            padding: None,
            limited: false,
            kern: None,
        }
    }

    /// A pair that the policy leaves alone.
    pub(crate) fn left_alone(policy: KernPolicy) -> KernReasons {
        KernReasons {
            decided: KernDecision::NeverKerned,
            policy: Some(policy),
            ..KernReasons::unread()
        }
    }
}

/// The kinds of pair that a designer's kerning policy tells apart. Each is
/// kerned by its own fraction of the pull (see the fractions in
/// [`KernModel`]).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PairKind {
    Capitals,
    CapitalLower,
    Lowercase,
    LowerCapital,
    /// A letter beside a mark of punctuation that sits low, at mid height
    /// or high.
    MarkLow,
    MarkMid,
    MarkHigh,
}

impl KernModel {
    /// The fraction of the pull that a pair of this kind is kerned by.
    pub fn share(&self, kind: PairKind) -> f64 {
        match kind {
            PairKind::Capitals => self.share_capitals,
            PairKind::CapitalLower => self.share_capital_lower,
            PairKind::Lowercase => self.share_lowercase,
            PairKind::LowerCapital => self.share_lower_capital,
            PairKind::MarkLow => self.share_mark_low,
            PairKind::MarkMid => self.share_mark_mid,
            PairKind::MarkHigh => self.share_mark_high,
        }
    }
}

/// How far the right letter can move in before the two bodies' extremes
/// meet anywhere. It is the least white between them, over the rows where
/// both have ink, minus the white between their extremes.
/// - It is nothing when the extremes face each other (two stems, K·i, N·o):
///   the designer set that distance with the sidebearings.
/// - It is the reach of an overhang when one letter sits under the other's
///   (T·o, P·period).
/// - It is the wedge between two diagonals (A·V).
///
/// It is never more than a third of the em.
fn slack(left: &Measured, right: &Measured, upm: f64) -> f64 {
    let facing = left.body[0]
        .iter()
        .zip(&right.body[1])
        .map(|(a, b)| a + b)
        .fold(f64::INFINITY, f64::min);
    if !facing.is_finite() {
        return 0.0;
    }
    (facing - (left.body_least[0] + right.body_least[1])).clamp(0.0, 0.35 * upm)
}

/// A mark's slack, read in the plane: how far it can move in toward the
/// letter while their ink stays `clearance` apart in every direction, minus
/// the distance at which their extremes stand that far apart.
/// - Where the mark stands under or over an overhang, it is the reach of
///   the overhang.
/// - After a foot or a stem that is the letter's extreme, it is nothing.
/// - For a mark that shares no row with the letter (a quote over a
///   lowercase letter), it is the room that the letter's shoulder leaves.
///
/// Serifs count too: a mark keeps clear of every edge. It is never more
/// than a third of the em.
fn mark_slack(left: &Measured, right: &Measured, clearance: f64, upm: f64) -> f64 {
    let extreme = |edges: &[Option<f64>]| {
        edges
            .iter()
            .flatten()
            .copied()
            .fold(f64::INFINITY, f64::min)
    };
    let apart = extreme(&left.leaned[0]) + extreme(&right.leaned[1]);
    if !apart.is_finite() {
        return 0.0;
    }
    let room = -tightest_kern(left, right, clearance);
    (room - (apart - clearance)).clamp(0.0, 0.35 * upm)
}

/// What draws a pair together before any designer's policy: its kind and
/// the pull, in font units, at least 0. For two letters, the pull is the
/// geometric mean of two values. One is what the white calls for (the kern
/// that would show the stems' white). The other is the slack (how far the
/// letter can come in at all). Each explains part of what designers kern,
/// but is wrong on its own. For a mark of punctuation, the pull is the slack
/// alone: the overhang that the mark sits under or over. `None` for a pair
/// that is never kerned.
fn pull(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
    stems: &Stems,
) -> Option<(PairKind, f64)> {
    let kind = pair_kind(m, font, left, right).ok()?;
    Some((kind, pair_numbers(m, font, left, right, stems).pull))
}

/// The fraction of its slack that a mark of punctuation is kerned by: all
/// of it for a mark that tucks, and the model's fraction for an upright
/// mark, where the model kerns such marks at all. `None` for a mark that is
/// left alone.
fn mark_share(m: &KernModel, mark: &Measured) -> Option<f64> {
    if mark.as_left().tucks {
        Some(1.0)
    } else if mark.as_left().upright_mark && m.upright_marks > 0.0 {
        Some(m.upright_marks)
    } else if mark.as_left().sentence_mark && m.sentence_mark_gate > 0.0 {
        Some(1.0)
    } else {
        None
    }
}

/// The kind of a pair, whose fraction of the pull it is kerned by, or the
/// rule that leaves the pair alone. This is what the policy decides about
/// the two glyphs before a row of either is read.
fn pair_kind(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
) -> std::result::Result<PairKind, KernPolicy> {
    if let Some(policy) = left.as_left().left_alone(right.as_right()) {
        return Err(policy);
    }
    // A figure of a tabular set keeps its width beside a mark, as it does
    // beside every figure except a padded one (see [`FigureNorm`]). The
    // exception is when the model kerns such pairs (see
    // [`KernModel::tabular_marks`]).
    let (l, r) = (left.as_left(), right.as_right());
    if ((l.tabular && r.punctuation) || (l.punctuation && r.tabular)) && m.tabular_marks <= 0.0 {
        return Err(KernPolicy::TabularFigure);
    }
    let metrics = &font.metrics;
    if left.as_left().punctuation || right.as_right().punctuation {
        let mark = if left.as_left().punctuation {
            left
        } else {
            right
        };
        if mark_share(m, mark).is_none() {
            return Err(KernPolicy::MarkDoesNotTuck);
        }
        let centre = (mark.top + mark.bottom) / 2.0;
        return Ok(if centre < 0.3 * metrics.x_height {
            PairKind::MarkLow
        } else if centre > metrics.x_height {
            PairKind::MarkHigh
        } else {
            PairKind::MarkMid
        });
    }
    // Lining figures stand on the baseline at about cap height, as
    // capitals do: two figures are kerned as two capitals are.
    let capital = |k: Kind| (k.upper && !k.lower) || k.figure;
    Ok(match (capital(left.as_left()), capital(right.as_right())) {
        (true, true) => PairKind::Capitals,
        (true, false) => PairKind::CapitalLower,
        (false, true) => PairKind::LowerCapital,
        (false, false) => PairKind::Lowercase,
    })
}

/// What each glyph of a font counts as for the voice, read once. It gives
/// the voice number that a pair of them is kerned by (see
/// [`VoiceKinds::slot`]), without reading a row of either. The voice uses
/// this to weigh what it learns.
pub(crate) struct VoiceKinds<'a> {
    /// `[right side, left side]` of each glyph: what it counts as when it is
    /// the left glyph of a pair, and when it is the right one (see
    /// [`Kind::of_side`]).
    kinds: std::collections::HashMap<&'a str, [Kind; 2]>,
    upright_marks: bool,
    sentence_marks: bool,
    tabular_marks: bool,
}

impl<'a> VoiceKinds<'a> {
    pub(crate) fn of(m: &KernModel, font: &'a Font) -> VoiceKinds<'a> {
        VoiceKinds {
            kinds: font
                .glyphs
                .values()
                .map(|g| {
                    (
                        g.name.as_str(),
                        [Kind::of_side(font, g, 0), Kind::of_side(font, g, 1)],
                    )
                })
                .collect(),
            upright_marks: m.upright_marks > 0.0,
            sentence_marks: m.sentence_mark_gate > 0.0,
            tabular_marks: m.tabular_marks > 0.0,
        }
    }

    /// The voice number that the pair `left`·`right` is kerned by, as
    /// [`pair_kind`] would sort it:
    /// - 0: two capitals;
    /// - 1: a capital before a lowercase letter;
    /// - 2: two lowercase letters;
    /// - 3: a lowercase letter before a capital;
    /// - 4: a letter beside a mark of punctuation.
    ///
    /// `None` for a pair that the policy leaves alone, or a glyph that the
    /// font lacks.
    pub(crate) fn slot(&self, left: &str, right: &str) -> Option<usize> {
        let (l, r) = (self.kinds.get(left)?[0], self.kinds.get(right)?[1]);
        if l.left_alone(r).is_some() {
            return None;
        }
        if ((l.tabular && r.punctuation) || (l.punctuation && r.tabular)) && !self.tabular_marks {
            return None;
        }
        if l.punctuation || r.punctuation {
            let mark = if l.punctuation { l } else { r };
            return (mark.tucks
                || (mark.upright_mark && self.upright_marks)
                || (mark.sentence_mark && self.sentence_marks))
                .then_some(4);
        }
        let capital = |k: Kind| (k.upper && !k.lower) || k.figure;
        Some(match (capital(l), capital(r)) {
            (true, true) => 0,
            (true, false) => 1,
            (false, false) => 2,
            (false, true) => 3,
        })
    }

    /// What `glyph` counts as on one side, for counting the pairs of each
    /// kind: 0 a capital, 1 another letter, 2 a mark of punctuation that the
    /// measure kerns; `None` for a glyph that is never kerned. `side` 0 is
    /// its right side (as the left glyph of a pair), 1 its left side.
    pub(crate) fn side(&self, glyph: &str, side: usize) -> Option<usize> {
        let kind = self.kinds.get(glyph)?[side];
        if kind.never_kerned().is_some() {
            return None;
        }
        if kind.punctuation {
            return (kind.tucks
                || (kind.upright_mark && self.upright_marks)
                || (kind.sentence_mark && self.sentence_marks))
                .then_some(2);
        }
        Some(if (kind.upper && !kind.lower) || kind.figure {
            0
        } else {
            1
        })
    }
}

/// The steps of [`pull`]: the pull and the values that it was made of.
struct PullParts {
    kind: PairKind,
    slack: f64,
    /// The least slack two letters need; `None` for a mark, which has no
    /// such gate.
    slack_needed: Option<f64>,
    /// What the white calls for, where it was read.
    white: Option<f64>,
    /// The near point (p10) and the open part (median-to-p75) of the pair's
    /// white, unkerned, and the floor that the near point keeps; where the
    /// white was read (see [`white_ask`]).
    near: Option<f64>,
    open: Option<f64>,
    near_floor: Option<f64>,
    /// The pair's white as a depth-limited area, and the depth that it was
    /// read to (see [`WhiteAsk`]).
    white_area: Option<f64>,
    depth: Option<f64>,
    pull: f64,
}

impl PullParts {
    /// [`PullParts`] with no white read: for a pair kerned without its white
    /// (a mark, two tabular figures).
    fn without_white(
        kind: PairKind,
        slack: f64,
        slack_needed: Option<f64>,
        pull: f64,
    ) -> PullParts {
        PullParts {
            kind,
            slack,
            slack_needed,
            white: None,
            near: None,
            open: None,
            near_floor: None,
            white_area: None,
            depth: None,
            pull,
        }
    }

    /// The white read of a pair, carried into its parts.
    fn with_white(
        kind: PairKind,
        slack: f64,
        slack_needed: Option<f64>,
        pull: f64,
        ask: WhiteAsk,
    ) -> PullParts {
        PullParts {
            kind,
            slack,
            slack_needed,
            white: Some(ask.kern),
            near: Some(ask.near),
            open: Some(ask.open),
            near_floor: Some(ask.floor),
            white_area: Some(ask.area),
            depth: Some(ask.depth),
            pull,
        }
    }
}

/// The pull of a pair with its parts, or the rule that leaves the pair
/// alone. With `whole`, the white is read for an explanation, even where it
/// decides nothing (a pair without slack, a mark). The pull is the same
/// either way.
fn pull_parts(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
    stems: &Stems,
    whole: bool,
) -> std::result::Result<PullParts, KernPolicy> {
    let kind = pair_kind(m, font, left, right)?;
    let upm = f64::from(font.metrics.upm);
    let pen = (left.pen + right.pen) / 2.0;
    // Two figures of a tabular set keep their common width. Only the padding
    // of two narrow figures pulls them together, and the deciding code
    // closes it (see [`figure_padding`]).
    if left.as_left().tabular && right.as_right().tabular {
        return Ok(PullParts::without_white(kind, 0.0, None, 0.0));
    }
    if left.as_left().punctuation || right.as_right().punctuation {
        let mark = if left.as_left().punctuation {
            left
        } else {
            right
        };
        // A tucking mark is kerned by its slack. An upright one is kerned by
        // the model's fraction of it, where the model kerns such marks at
        // all.
        let Some(of_slack) = mark_share(m, mark) else {
            return Err(KernPolicy::MarkDoesNotTuck);
        };
        let slack = of_slack
            * if m.mark_clearance > 0.0 {
                let (_, stem) = stem_for(m, font, left, right, stems);
                mark_slack(left, right, m.mark_clearance * stem.nearest, upm)
            } else {
                slack(left, right, upm)
            };
        let ask = whole.then(|| {
            let (capitals, stem) = stem_for(m, font, left, right, stems);
            white_ask(m, font, left, right, capitals, stem.white, pen)
        });
        // `?` and `!` close up only where they stand visibly apart: where
        // their slack is at least the gate's fraction of the stems' gap.
        let gated = mark.as_left().sentence_mark && !mark.as_left().tucks && m.upright_marks <= 0.0;
        let slack_needed = gated.then(|| {
            let (_, stem) = stem_for(m, font, left, right, stems);
            m.sentence_mark_gate * stem.apart
        });
        let pull = match slack_needed {
            Some(needed) if slack < needed => 0.0,
            _ => slack,
        };
        return Ok(match ask {
            Some(ask) => PullParts::with_white(kind, slack, slack_needed, pull, ask),
            None => PullParts::without_white(kind, slack, slack_needed, pull),
        });
    }
    let slack = slack(left, right, upm);
    let (capitals, stem) = stem_for(m, font, left, right, stems);
    let slack_needed = m.slack_gate * stem.apart;
    if slack < slack_needed {
        return Ok(
            match whole.then(|| white_ask(m, font, left, right, capitals, stem.white, pen)) {
                Some(ask) => PullParts::with_white(kind, slack, Some(slack_needed), 0.0, ask),
                None => PullParts::without_white(kind, slack, Some(slack_needed), 0.0),
            },
        );
    }
    let ask = white_ask(m, font, left, right, capitals, stem.white, pen);
    let asked = ask.kern.min(0.0);
    Ok(PullParts::with_white(
        kind,
        slack,
        Some(slack_needed),
        (asked.abs() * slack).sqrt(),
        ask,
    ))
}

/// The zone that a pair is measured in, and the stems that it is measured
/// against. A lowercase letter is measured on its x-height body. Capitals,
/// and a capital with punctuation as tall, are measured on the capital zone.
fn stem_for(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
    stems: &Stems,
) -> (bool, StemReference) {
    let capitals = !(left.as_left().lower || right.as_right().lower)
        && zone(font, left.top.min(right.top)).1 > font.metrics.x_height;
    let reference = if capitals { stems.capital } else { stems.lower };
    let pen = (left.pen + right.pen) / 2.0;
    (
        capitals,
        reference.unwrap_or_else(|| flat_stems(m, pen, stems.tightness)),
    )
}

/// What the white of a pair calls for, and what it shows. It is the kern
/// that makes the open part (the median-to-p75 white) show as much white as
/// two stems show (`target`). The kern is held back so that the near point
/// (the 10th percentile) never falls below [`NEAR_FLOOR`] of the stems'
/// white. A pair whose nearest rows crowd is not kerned tighter, however
/// open it looks above them.
struct WhiteAsk {
    /// The kern that the white calls for: negative for an open pair,
    /// positive for a crowded one; 0 where the two share no rows.
    kern: f64,
    /// The near point (p10) of the pair's white, unkerned.
    near: f64,
    /// The open part (the median-to-p75 white), unkerned.
    open: f64,
    /// The floor that the near point keeps.
    floor: f64,
    /// The pair's white as a depth-limited area, unkerned, and the depth that
    /// each side was read to (see [`AREA_DEPTH`]), in font units.
    area: f64,
    depth: f64,
}

/// The kerns that [`solve_kern`] searches between, in font units.
fn solve_kern_bracket(upm: f64) -> (f64, f64) {
    (-0.6 * upm, 0.3 * upm)
}

/// The kern where `measure` crosses 0, found by halving the range that it is
/// monotonic over: the kern at which a white reaches the target.
fn solve_kern(mut measure: impl FnMut(f64) -> f64, upm: f64) -> f64 {
    let (mut low, mut high) = solve_kern_bracket(upm);
    for _ in 0..40 {
        let mid = (low + high) / 2.0;
        if measure(mid) < 0.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    (low + high) / 2.0
}

/// The measured rows of a pair, read once, so that the pair's white at any
/// kern is a matter of arithmetic: the near point, the open part, the area,
/// and the plain percentiles that a comparison with other fonts reads.
/// [`white_ask`] solves on this. A trial (`kern try`) and a comparison
/// (`kern compare`) read it at the kerns that they are given.
struct WhiteRows {
    /// The rows that the pair is measured on, with their weights; empty
    /// where the two share no rows.
    rows: Vec<(usize, f64)>,
    /// The measured rows, read in full (for the near point) and with open
    /// white discounted (for the open part), as `seen` reads them.
    plain: PairRows,
    enclosed: PairRows,
    /// Each measured row's white, read [`AREA_DEPTH`] deep on both sides, in
    /// font units, unkerned, with its weight.
    deep: Vec<(f64, f64)>,
    /// Each measured row's plain gap between the two letters, unkerned, in
    /// font units. It is the horizontal distance from ink to ink in the
    /// letters' own frame, with each side read at most the depth limit past
    /// its outermost ink, and with no cone and no fading. The owner's
    /// comparison against other fonts measures this (see
    /// [`WhiteRows::percentiles_at`]).
    gap: Vec<(f64, f64)>,
    /// The most that a row of `deep` can show: both sides at the limit.
    depth_both: f64,
    /// The depth that each side was read to, in font units.
    depth: f64,
    pen: f64,
    upm: f64,
    /// The stems' white that the pair is measured against (what two of the
    /// font's stems show, as `seen` reads it), and the floor under the near
    /// point.
    target: f64,
    floor: f64,
    open_target: f64,
}

/// What a pair's white shows at one kern.
struct WhiteAt {
    near: f64,
    open: f64,
    area: f64,
}

impl WhiteRows {
    fn new(
        m: &KernModel,
        font: &Font,
        left: &Measured,
        right: &Measured,
        capitals: bool,
        target: f64,
        pen: f64,
    ) -> WhiteRows {
        let rows = pair_rows(m, font, left, right, capitals, m.margin);
        let upm = f64::from(font.metrics.upm);
        let zone = usize::from(capitals);
        // A side with no near ink on nearly every measured row is a pocket
        // that the other letter tucks into (o under T's bar). It is read
        // deeper, by how much of a pocket it is.
        let blend = |g: &Measured, side: usize| -> Vec<f64> {
            let w = pocket_weight(m, g, side, &rows, pen);
            g.white[zone][side]
                .iter()
                .zip(&g.pocket[zone][side])
                .map(|(a, b)| a + w * (b - a))
                .collect()
        };
        let (l, r) = (blend(left, 0), blend(right, 1));
        // Open white counts less than enclosed white. A row of the pair's white
        // is enclosed where it is wider than some row above and some row below.
        // That is a hole bounded by ink, like the eye of an о, the wedge between
        // A and V where the two diagonals nest, or the space under T's bar that
        // the next letter's bowl fills. A row is open where it runs to the top
        // or the bottom of the zone: the hole under Г's arm or Т's bar that
        // nothing closes. The open rows count [`OPEN_DISCOUNT`] less, so that
        // hole does not count as a gap that the kern then tries to close into
        // a collision.
        let white_at: Vec<f64> = rows.iter().map(|(i, _)| l[*i] + r[*i]).collect();
        let mut wider_above = vec![false; rows.len()];
        let mut least = f64::INFINITY;
        for (idx, &w) in white_at.iter().enumerate() {
            wider_above[idx] = w > least;
            least = least.min(w);
        }
        let mut wider_below = vec![false; rows.len()];
        least = f64::INFINITY;
        for (idx, &w) in white_at.iter().enumerate().rev() {
            wider_below[idx] = w > least;
            least = least.min(w);
        }
        let enclosure: Vec<f64> = rows
            .iter()
            .enumerate()
            .map(|(idx, _)| {
                if wider_above[idx] && wider_below[idx] {
                    1.0
                } else {
                    1.0 - m.open_discount
                }
            })
            .collect();
        let enclosed = PairRows::new(m, &l, &r, &rows, pen, Some(&enclosure));
        let plain = PairRows::new(m, &l, &r, &rows, pen, None);
        // The area: each side read to the depth limit, with nothing
        // discounted, in plain units. So a hole that the capped reading cuts
        // off is shown whole.
        let depth = m.area_depth * pen;
        let deep: Vec<(f64, f64)> = rows
            .iter()
            .map(|(i, weight)| {
                let white = left.deep[zone][0][*i] + right.deep[zone][1][*i];
                (white, *weight)
            })
            .collect();
        let side_gap = |g: &Measured, side: usize, i: usize| -> f64 {
            let limit = g.outermost[side] + depth;
            g.leaned[side][i].map_or(limit, |e| e.min(limit))
        };
        let gap: Vec<(f64, f64)> = rows
            .iter()
            .map(|(i, weight)| (side_gap(left, 0, *i) + side_gap(right, 1, *i), *weight))
            .collect();
        WhiteRows {
            rows,
            plain,
            enclosed,
            deep,
            gap,
            depth_both: 2.0 * depth,
            depth,
            pen,
            upm,
            target,
            floor: m.near_floor * target,
            open_target: m.open_target * target,
        }
    }

    /// The near point, the open part and the area of the pair's white with
    /// `kern` applied.
    fn at(&self, m: &KernModel, kern: f64) -> WhiteAt {
        if self.rows.is_empty() {
            return WhiteAt {
                near: 0.0,
                open: 0.0,
                area: 0.0,
            };
        }
        WhiteAt {
            near: percentile(&self.plain.distribution(m, kern, self.pen), 0.10),
            open: band_mean(&self.enclosed.distribution(m, kern, self.pen), 0.5, 0.75),
            area: self.area_at(kern),
        }
    }

    /// The weighted mean, over the measured rows, of the depth-limited white
    /// with `kern` applied, in font units.
    fn area_at(&self, kern: f64) -> f64 {
        let (sum, weight) = self
            .deep
            .iter()
            .fold((0.0, 0.0), |(s, w), (white, weight)| {
                (
                    s + (white + kern).clamp(0.0, self.depth_both) * weight,
                    w + weight,
                )
            });
        sum / weight.max(f64::MIN_POSITIVE)
    }

    /// The plain gap between the two letters at `kern`, row by row over the
    /// measured rows (see `gap`): its 10th, 25th, 50th and 75th percentiles,
    /// in font units. The owner's comparison of a pair against other fonts
    /// measures this. The white that the eye sees is for the measure; this
    /// is the distance that a ruler reads. So a comparison reads every font
    /// the same way.
    fn percentiles_at(&self, kern: f64) -> [f64; 4] {
        if self.rows.is_empty() {
            return [0.0; 4];
        }
        let mut rows: Vec<(f64, f64)> = self
            .gap
            .iter()
            .map(|(gap, weight)| ((gap + kern).clamp(0.0, self.depth_both), *weight))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        [0.10, 0.25, 0.50, 0.75].map(|p| percentile(&rows, p))
    }

    /// The kern that the white calls for: the open part brought to the stems'
    /// white (with [`AREA_WEIGHT`] of the area beside it). It is held back so
    /// that the near point never falls below its floor. The floor holds a
    /// pair back but never pushes it apart. A pair whose near point already
    /// crowds is not kerned tighter, and is otherwise left to the shapes.
    fn ask(&self, m: &KernModel) -> WhiteAsk {
        let rest = self.at(m, 0.0);
        if self.rows.is_empty() {
            return WhiteAsk {
                kern: 0.0,
                near: 0.0,
                open: 0.0,
                floor: 0.0,
                area: 0.0,
                depth: self.depth,
            };
        }
        // The white shown grows with the kern. The objective is the open
        // part, and the near point is only a floor under it. Enclosure
        // weights only the objective. The near floor reads the true white, so
        // a tight near point still holds a pair back, however open its white
        // looks above it. Where the area is weighed, it is read as `seen`
        // reads a white, so it is in the same units as the target.
        let objective = solve_kern(
            |kern| {
                let open = band_mean(&self.enclosed.distribution(m, kern, self.pen), 0.5, 0.75);
                let judged = if m.area_weight > 0.0 {
                    let area = seen(m, self.area_at(kern), self.pen);
                    (1.0 - m.area_weight) * open + m.area_weight * area
                } else {
                    open
                };
                judged - self.open_target
            },
            self.upm,
        );
        let floor_kern = if m.near_floor > 0.0 {
            solve_kern(
                |kern| percentile(&self.plain.distribution(m, kern, self.pen), 0.10) - self.floor,
                self.upm,
            )
        } else {
            f64::NEG_INFINITY
        };
        WhiteAsk {
            kern: objective.max(floor_kern.min(0.0)),
            near: rest.near,
            open: rest.open,
            floor: self.floor,
            area: rest.area,
            depth: self.depth,
        }
    }

    /// The kern at which the near point meets its floor: the tightest kern
    /// that the floor allows. It is positive where the pair's near point
    /// already crowds unkerned (an arm over the next letter). The measure
    /// never pushes a pair apart for its floor (see [`WhiteRows::ask`]); a
    /// comparison reports how far it would have to go.
    fn floor_kern(&self, m: &KernModel) -> f64 {
        if self.rows.is_empty() || m.near_floor <= 0.0 {
            return f64::NEG_INFINITY;
        }
        solve_kern(
            |kern| percentile(&self.plain.distribution(m, kern, self.pen), 0.10) - self.floor,
            self.upm,
        )
    }
}

fn white_ask(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
    capitals: bool,
    target: f64,
    pen: f64,
) -> WhiteAsk {
    WhiteRows::new(m, font, left, right, capitals, target, pen).ask(m)
}

/// What a pair's white shows at one kern, for a trial of candidate values
/// (`kern try`) or a comparison against other fonts (`kern compare`). These
/// are the numbers that `kern explain` gives for the pair unkerned, read
/// with the kern applied, beside the plain percentiles of the white between
/// the two letters.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct PairWhite {
    /// The kern that the reading was made at.
    pub kern: f64,
    /// The near point (p10) of the pair's white at that kern, as the
    /// measure sees it; the floor that it should keep; and whether it keeps
    /// the floor.
    pub near: f64,
    pub near_floor: f64,
    pub under_floor: bool,
    /// The open part (the median-to-p75 white) at that kern, and the stems'
    /// white that it is measured against. At the stems' white, the pair shows
    /// as much white as two of the font's own stems show.
    pub open: f64,
    pub stems: f64,
    /// The white as a depth-limited area at that kern (see
    /// `KernReasons::white_area`), and the depth that each side was read to.
    pub white_area: f64,
    pub depth: f64,
    /// The plain gap between the two letters at that kern, row by row over
    /// the measured rows, ink to ink with no cone, with each side read at
    /// most to the depth limit: its 10th, 25th, 50th and 75th percentiles, in
    /// font units.
    pub percentiles: [f64; 4],
    /// The same for two of the font's own stems (Н·Н, n·n), unkerned: the
    /// rhythm that the pair's percentiles are compared with (a pair at 1.0
    /// of it stands as the stems stand).
    pub stems_percentiles: [f64; 4],
    /// Whether the two letters' ink comes nearer at that kern than the
    /// measure allows (see `KernReasons::clearance`), and whether it overlaps
    /// or almost touches.
    pub crowds: bool,
    pub touches: bool,
}

/// [`PairWhite`] for `left`·`right` at each of `kerns`, in the voice and
/// with the settings of the font's own run, with both glyphs read once.
/// `None` where either has no outline, or the policy never kerns the pair.
pub fn pair_whites_at(
    font: &Font,
    left: &str,
    right: &str,
    kerns: &[f64],
) -> Result<Option<Vec<PairWhite>>> {
    let (model, _, _) = effective_model(font)?;
    pair_whites_at_with(&model, font, left, right, kerns)
}

/// [`pair_whites_at`] under another model. A reference font read for a
/// comparison is measured under the measure's own model, whatever its voice
/// (the white that a pair shows is read before any fraction is applied).
pub fn pair_whites_at_with(
    model: &KernModel,
    font: &Font,
    left: &str,
    right: &str,
    kerns: &[f64],
) -> Result<Option<Vec<PairWhite>>> {
    let tightness = font.auto_kerning.as_ref().and_then(|run| run.tightness);
    let rule = SpacingRule {
        tightness: tightness.unwrap_or(SpacingRule::default().tightness),
        ..Default::default()
    };
    let m = &model.in_font(font, tightness)?;
    let (Some(l), Some(r)) = (
        measured(m, font, font.glyph(left)?)?,
        measured(m, font, font.glyph(right)?)?,
    ) else {
        return Ok(None);
    };
    if l.as_left().left_alone(r.as_right()).is_some() || pair_kind(m, font, &l, &r).is_err() {
        return Ok(None);
    }
    let stems = Stems::of(m, font, &rule, tightness)?;
    let (capitals, stem) = stem_for(m, font, &l, &r, &stems);
    let pen = (l.pen + r.pen) / 2.0;
    let rows = WhiteRows::new(m, font, &l, &r, capitals, stem.white, pen);
    // The stems that the pair is measured against, read the same way, so
    // that the percentiles can be compared with them.
    let stem_names = if capitals {
        CAPITAL_STEMS
    } else {
        LOWERCASE_STEMS
    };
    let stems_percentiles = stem_names
        .iter()
        .filter_map(|n| font.glyphs.get(*n))
        .find(|g| !g.outline.is_empty())
        .and_then(|g| measured(m, font, g).ok().flatten())
        .map(|read| {
            WhiteRows::new(m, font, &read, &read, capitals, stem.white, pen).percentiles_at(0.0)
        })
        .unwrap_or([0.0; 4]);
    let (nearest, touching) = clearance_kerns(m, &l, &r, &stem);
    Ok(Some(
        kerns
            .iter()
            .map(|&kern| {
                let at = rows.at(m, kern);
                PairWhite {
                    kern,
                    near: at.near,
                    near_floor: rows.floor,
                    under_floor: at.near < rows.floor,
                    open: at.open,
                    stems: rows.target,
                    white_area: at.area,
                    depth: rows.depth,
                    percentiles: rows.percentiles_at(kern),
                    stems_percentiles,
                    crowds: nearest.is_finite() && kern < nearest,
                    touches: touching.is_finite() && kern < touching,
                }
            })
            .collect(),
    ))
}

/// The kern at which `left`·`right`'s plain white, read over the stems'
/// white (its median over theirs, see [`PairWhite::percentiles`]), reaches
/// `ratio`: what a set of reference fonts shows for the same pair. The kern
/// is held back so that the near point never falls below its floor. Returns
/// `(kern, held)`, where `held` says that the floor decided. `None` where
/// the pair cannot be read.
pub fn kern_meeting(
    font: &Font,
    left: &str,
    right: &str,
    ratio: f64,
) -> Result<Option<(f64, bool)>> {
    let (model, _, _) = effective_model(font)?;
    let tightness = font.auto_kerning.as_ref().and_then(|run| run.tightness);
    let rule = SpacingRule {
        tightness: tightness.unwrap_or(SpacingRule::default().tightness),
        ..Default::default()
    };
    let m = &model.in_font(font, tightness)?;
    let (Some(l), Some(r)) = (
        measured(m, font, font.glyph(left)?)?,
        measured(m, font, font.glyph(right)?)?,
    ) else {
        return Ok(None);
    };
    if l.as_left().left_alone(r.as_right()).is_some() || pair_kind(m, font, &l, &r).is_err() {
        return Ok(None);
    }
    let stems = Stems::of(m, font, &rule, tightness)?;
    let (capitals, stem) = stem_for(m, font, &l, &r, &stems);
    let pen = (l.pen + r.pen) / 2.0;
    let rows = WhiteRows::new(m, font, &l, &r, capitals, stem.white, pen);
    let stem_names = if capitals {
        CAPITAL_STEMS
    } else {
        LOWERCASE_STEMS
    };
    let Some(unit) = stem_names
        .iter()
        .filter_map(|n| font.glyphs.get(*n))
        .find(|g| !g.outline.is_empty())
        .and_then(|g| measured(m, font, g).ok().flatten())
        .map(|read| {
            WhiteRows::new(m, font, &read, &read, capitals, stem.white, pen).percentiles_at(0.0)[2]
        })
        .filter(|unit| *unit > 0.0)
    else {
        return Ok(None);
    };
    if rows.rows.is_empty() {
        return Ok(None);
    }
    let at = |kern: f64| rows.percentiles_at(kern)[2] / unit - ratio;
    // No kern within the search reaches the ratio (the pair's white is
    // capped under it, or over it at every kern). Then there is no meeting
    // point to report, and the search's own edge must not be reported as
    // one.
    let (low, high) = solve_kern_bracket(rows.upm);
    if at(low) >= 0.0 || at(high) < 0.0 {
        return Ok(None);
    }
    let wanted = solve_kern(at, rows.upm);
    let floor_kern = rows.floor_kern(m);
    let held = wanted < floor_kern;
    Ok(Some(((wanted.max(floor_kern) * 10.0).round() / 10.0, held)))
}

/// The smallest kern worth keeping for a pair, in font units: a fraction of
/// the unit that the two glyphs are read in ([`SMALLEST`], or
/// [`SMALLEST_LATIN`] where either is a Latin letter).
fn smallest_kern(m: &KernModel, left: &Measured, right: &Measured) -> f64 {
    let unit = (left.pen + right.pen) / 2.0;
    unit * if left.as_left().figure || right.as_right().figure {
        m.figure_smallest
    } else if left.as_left().latin || right.as_right().latin {
        m.smallest_latin
    } else {
        m.smallest
    }
}

/// The fraction of the smallest kern above which a smaller kern is kept in
/// reduced form (see [`SHRINK_FROM`]). Two letters, the rhythm of a word,
/// get a reduced kern. A pair with a mark of punctuation or a figure in it
/// is dropped under its smallest, as before. This was measured on the text
/// of 32 shipping Latin and Cyrillic text faces (the text test of
/// `kern_fidelity`, 2026-10-09), with reduced kerns for marks too. From a
/// half, the error summed over the faces' letter pairs fell (capitals from
/// 30.7 to 28.4). But beside marks it rose from 17.7 to 19.4, and the prose
/// of 8 faces came out worse than unkerned, where before 4 did. The error
/// for marks rose at every fraction tried. Marks tuck under overhangs by
/// their slack alone, and the fonts leave their small tucks at 0. The
/// figures' smallest was fitted separately (see [`FIGURE_SMALLEST`]).
fn shrink_from(m: &KernModel, kind: PairKind, left: &Measured, right: &Measured) -> f64 {
    let mark = matches!(
        kind,
        PairKind::MarkLow | PairKind::MarkMid | PairKind::MarkHigh
    );
    if mark || left.as_left().figure || right.as_right().figure {
        1.0
    } else {
        m.shrink_from
    }
}

/// The fraction of the pull that a pair is kerned by: its kind's fraction.
/// For a pair with a figure in it, that fraction is multiplied by
/// [`KernModel::figure_share`].
fn pair_share(m: &KernModel, kind: PairKind, left: &Measured, right: &Measured) -> f64 {
    let figure = left.as_left().figure || right.as_right().figure;
    m.share(kind) * if figure { m.figure_share } else { 1.0 }
}

/// The tightest kern that keeps every point of the two outlines at least
/// `clearance` apart, in the plane, not just along a row. As the right
/// letter moves in from far away, a point of it can pass a point of the
/// left letter sideways only by coming within their height difference `dy`
/// of it. So wherever `dy < clearance`, the right point must stay to the
/// right by `√(clearance² − dy²)`, and the outermost ink of each row is the
/// point that binds. This keeps apart a tail under a foot, a comma under a
/// flange, and two serifs meeting at the top line. A period may still tuck
/// under the bowl of P, high above it.
fn tightest_kern(left: &Measured, right: &Measured, clearance: f64) -> f64 {
    let (l, r) = (&left.edges[0], &right.edges[1]);
    let reach = (clearance / ROW).ceil() as usize;
    // No two rows need more than the clearance straight across, minus the
    // left row's edge and the right side's least edge. Rows are read
    // nearest the edge first. So once that bound cannot beat the value
    // found, no later row can either: the same maximum, found sooner.
    let widest = (clearance * clearance).sqrt();
    let least_right = right.edge_least[1];
    let mut kern = f64::NEG_INFINITY;
    for &i in &left.nearest_first[0] {
        let i = i as usize;
        let Some(gap_left) = l[i] else { continue };
        if widest - (gap_left + least_right) <= kern {
            break;
        }
        let lo = i.saturating_sub(reach);
        let hi = (i + reach).min(r.len().saturating_sub(1));
        for (j, gap_right) in r.iter().enumerate().take(hi + 1).skip(lo) {
            let Some(gap_right) = gap_right else { continue };
            let dy = (j as f64 - i as f64).abs() * ROW;
            if dy < clearance {
                let need = (clearance * clearance - dy * dy).sqrt() - (gap_left + gap_right);
                kern = kern.max(need);
            }
        }
    }
    kern
}

/// What "two straight stems" means in a zone: the white that they show and
/// the plain distance between them, measured on the font's own stems.
/// `None` when a tightness is requested or the font has no stem letter.
/// Then two flat stems `2 × pen × tightness` apart are used instead (see
/// [`flat_stems`]).
fn stem_reference(
    m: &KernModel,
    font: &Font,
    capitals: bool,
    tightness: Option<f64>,
) -> Result<Option<StemReference>> {
    if tightness.is_some() {
        return Ok(None);
    }
    let names = if capitals {
        CAPITAL_STEMS
    } else {
        LOWERCASE_STEMS
    };
    let Some(stem) = names
        .iter()
        .filter_map(|n| font.glyphs.get(*n))
        .find(|g| !g.outline.is_empty())
    else {
        return Ok(None);
    };
    let Some(read) = measured(m, font, stem)? else {
        return Ok(None);
    };
    let zone = usize::from(capitals);
    let rows = pair_rows(m, font, &read, &read, capitals, f64::INFINITY);
    let [r, l] = &read.white[zone];
    let mut raw: Vec<f64> = read.edges[0]
        .iter()
        .zip(&read.edges[1])
        .filter_map(|(a, b)| Some((*a)? + (*b)?))
        .collect();
    if raw.is_empty() || rows.is_empty() {
        return Ok(None);
    }
    raw.sort_by(f64::total_cmp);
    let median = raw[raw.len() / 2];
    // How near the ink of two stems comes anywhere, in the plane: between
    // the stems of a sans, or between the serif tips of a serif face.
    // Kerning never brings ink nearer than a fraction of this, so a serif
    // pair is not pushed apart for standing as the font's own stems stand.
    let nearest = closest_approach(&read, &read, median);
    Ok(Some(StemReference {
        white: pair_white(m, r, l, &rows, 0.0, read.pen),
        apart: median,
        nearest,
    }))
}

/// What two of the font's stems show: the unit that kerning is measured in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StemReference {
    /// The white that the eye sees between them.
    white: f64,
    /// The plain distance between the stems.
    apart: f64,
    /// The least distance between their ink anywhere, in the plane.
    nearest: f64,
}

/// The least distance, in the plane, between the ink of `left` and the ink
/// of `right` set side by side with no kern; never more than `within`.
fn closest_approach(left: &Measured, right: &Measured, within: f64) -> f64 {
    let (l, r) = (&left.edges[0], &right.edges[1]);
    let reach = (within / ROW).ceil() as usize;
    let mut least = within;
    for (i, a) in l.iter().enumerate() {
        let Some(a) = a else { continue };
        let lo = i.saturating_sub(reach);
        let hi = (i + reach).min(r.len().saturating_sub(1));
        for (j, b) in r.iter().enumerate().take(hi + 1).skip(lo) {
            let Some(b) = b else { continue };
            let dy = (j as f64 - i as f64).abs() * ROW;
            let dx = (a + b).max(0.0);
            least = least.min((dx * dx + dy * dy).sqrt());
        }
    }
    least
}

/// Two flat stems `2 × pen × tightness` apart: the white that they show,
/// and the distance.
fn flat_stems(m: &KernModel, pen: f64, tightness: f64) -> StemReference {
    let apart = 2.0 * pen * tightness;
    StemReference {
        white: seen(m, apart, pen),
        apart,
        nearest: apart,
    }
}

/// The figures' own spacing, where the font's ten figures share one
/// advance. On each side (`[right, left]`, as a reading holds its sides),
/// it is the median over the ten of how far the body sits from the advance
/// edge at its extreme. (A serif is read as the stem that it stands on, as
/// the slack reads it.) Most figures fill the common width and keep their
/// own spacing. A narrow one (the 1) stands further in, and the difference
/// is padding: white that the width gives it, not the designer's spacing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FigureNorm {
    side: [f64; 2],
}

impl FigureNorm {
    /// The norm of the font's figures; `None` where they are not tabular, or
    /// fewer than two could be read.
    fn of(m: &KernModel, font: &Font) -> Result<Option<FigureNorm>> {
        if !figures_tabular(font) {
            return Ok(None);
        }
        let mut sides: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        for name in FIGURE_NAMES {
            let Some(glyph) = font.glyphs.get(name) else {
                continue;
            };
            let Some(read) = measured(m, font, glyph)? else {
                continue;
            };
            for (side, values) in sides.iter_mut().enumerate() {
                if read.body_least[side].is_finite() {
                    values.push(read.body_least[side]);
                }
            }
        }
        if sides.iter().any(|values| values.len() < 2) {
            return Ok(None);
        }
        let median = |values: &mut Vec<f64>| {
            values.sort_by(f64::total_cmp);
            values[values.len() / 2]
        };
        let [right, left] = &mut sides;
        Ok(Some(FigureNorm {
            side: [median(right), median(left)],
        }))
    }

    /// The padding that a reading has on one side beyond the figures' own
    /// spacing: 0 for a glyph that is not a figure of the tabular set, and
    /// for a figure that fills the width.
    fn padding(&self, read: &Measured, side: usize) -> f64 {
        if !read.kinds[side].tabular {
            return 0.0;
        }
        (read.body_least[side] - self.side[side]).max(0.0)
    }
}

/// The padding of two figures of a tabular set in a pair, on the sides that
/// face each other: the white that the common width puts between them,
/// beyond the figures' own spacing (see [`FigureNorm`]). 0 unless both are
/// padded by at least [`PADDED_FROM`] of the unit.
fn figure_padding(m: &KernModel, left: &Measured, right: &Measured, stems: &Stems) -> f64 {
    let Some(norm) = stems.figures else {
        return 0.0;
    };
    let (l, r) = (norm.padding(left, 0), norm.padding(right, 1));
    // Two padded figures close up (two 1s). A padded figure beside one that
    // fills the width stays (1 before 2). The shipping fonts that kern their
    // tabular figures kern the first case and seldom the second.
    let unit = (left.pen + right.pen) / 2.0;
    if l.min(r) < m.padded_from * unit {
        return 0.0;
    }
    l + r
}

/// The stems of both zones, read once per run.
pub(crate) struct Stems {
    lower: Option<StemReference>,
    capital: Option<StemReference>,
    /// The figures' own spacing where the font's figures are tabular.
    figures: Option<FigureNorm>,
    tightness: f64,
    /// One number for everything, besides the two sides themselves, that
    /// the numbers of a pair are read from (see [`pair_context`]). The
    /// numbers are stored under it (see `kern_pairs`).
    pub(crate) context: u64,
}

impl Stems {
    pub(crate) fn of(
        m: &KernModel,
        font: &Font,
        rule: &SpacingRule,
        tightness: Option<f64>,
    ) -> Result<Stems> {
        let lower = stem_reference(m, font, false, tightness)?;
        let capital = stem_reference(m, font, true, tightness)?;
        let tightness = tightness.unwrap_or(rule.tightness);
        Ok(Stems {
            lower,
            capital,
            figures: FigureNorm::of(m, font)?,
            tightness,
            context: pair_context(m, font, &lower, &capital, tightness),
        })
    }
}

/// The contexts that the numbers of `font`'s pairs are stored under: one
/// with its own stems, and one with the flat stems of the tightness that
/// `kern auto` was last given, if it was given one. A session records these
/// for the font.
pub(crate) fn pair_contexts(font: &Font) -> Vec<u64> {
    let run = font.auto_kerning.as_ref().and_then(|run| run.tightness);
    let mut contexts = Vec::new();
    for tightness in [None, run] {
        if tightness.is_none() && !contexts.is_empty() {
            continue;
        }
        let rule = SpacingRule {
            tightness: tightness.unwrap_or(SpacingRule::default().tightness),
            ..Default::default()
        };
        if let Ok(m) = KernModel::default().in_font(font, tightness)
            && let Ok(stems) = Stems::of(&m, font, &rule, tightness)
        {
            contexts.push(stems.context);
        }
    }
    contexts
}

/// One number for the context that a pair is read in: the version of the
/// measure, every depth, gate and threshold of the model, the font's stems
/// and its lines. The voice is not part of it. The fractions set what a
/// pair is kerned by, not what is read off it. So every fraction that the
/// voice scales counts as 0 here, and a change of voice finds the same
/// pairs.
fn pair_context(
    m: &KernModel,
    font: &Font,
    lower: &Option<StemReference>,
    capital: &Option<StemReference>,
    tightness: f64,
) -> u64 {
    let no_voice = Voice {
        capitals: 0.0,
        capital_lower: 0.0,
        lowercase: 0.0,
        lower_capital: 0.0,
        punctuation: 0.0,
    };
    let mut mix = crate::kern_pairs::Mix::default();
    mix.word(u64::from(KERN_MEASURE));
    mix.text(&format!("{:?}", m.voiced(&no_voice)));
    mix.text(&format!("{lower:?}{capital:?}"));
    mix.number(tightness);
    mix.text(&format!("{:?}", font.metrics));
    mix.number(font.style.rules.overshoot);
    mix.number(ROW);
    mix.number(ROW_AT);
    mix.finish()
}

/// Glyphs whose edges measure the same, so that they kern the same. Each
/// class lists its members in the order given. The first member is the
/// representative that gets measured.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KernClasses {
    /// Grouped by right edge: these stand on the left of a pair.
    pub left: Vec<Vec<String>>,
    /// Grouped by left edge: these stand on the right of a pair.
    pub right: Vec<Vec<String>>,
}

/// What glyphs must share to be in one class, besides their sides:
/// lowercase, capital, punctuation, and the alphabet. A class never holds
/// two alphabets, since the policy never pairs a letter with a letter of
/// another alphabet (see [`Kind::kept_apart`]), and each alphabet keeps its
/// own smallest kern. A figure of a Private Use script is kept apart from
/// its letters too, since the policy never pairs it with one.
type ClassKind = (bool, bool, bool, Option<&'static str>, bool);

fn class_kind(kind: Kind) -> ClassKind {
    (
        kind.lower,
        kind.upper,
        kind.punctuation,
        kind.alphabet,
        kind.numeral,
    )
}

/// Sort `names` into kerning classes by reading their sides, so that a
/// class shares one measurement and one table entry (see [`reads_alike`]).
/// Glyphs without an outline are left out. A class never mixes lowercase
/// with capitals, letters with punctuation, one alphabet with another, or
/// one pen with another, since the kerning policy and the measure treat
/// those separately. Classes are found, never written by hand.
pub fn kern_classes(m: &KernModel, font: &Font, names: &[&str]) -> Result<KernClasses> {
    let m = &m.in_font(font, None)?;
    let readings = read_all(m, font, names)?;
    gather_classes(font, names, &readings)
}

/// Every glyph of `names` read (see [`measured`]), on as many threads as
/// the machine has, in the order given.
fn read_all(m: &KernModel, font: &Font, names: &[&str]) -> Result<Vec<Option<Measured>>> {
    on_threads(names.len(), |i| -> Result<Option<Measured>> {
        measured(m, font, font.glyph(names[i])?)
    })
    .into_iter()
    .collect()
}

/// Glyphs whose sides measure alike for kerning (see [`reads_alike`]), in
/// the order of `names`. Each class has its plainest member first: the one
/// with ink on the fewest rows of that side. So the others hold all of its
/// ink and more (an accent, a descender, a cedilla), and the effect of that
/// extra ink is found as their exceptions (see `auto_kern_with`).
fn gather_classes(
    font: &Font,
    names: &[&str],
    readings: &[Option<Measured>],
) -> Result<KernClasses> {
    let (bottom, rows) = band(font);
    let zones = zone_rows(font, bottom, rows);
    let mut sides: Vec<Vec<Vec<String>>> = Vec::with_capacity(2);
    // Side 0, the right edges: glyphs that stand on the left of a pair.
    for side in [0usize, 1] {
        // Each class as its first member's reading, its pen and its members.
        let mut classes: Vec<(usize, f64, Vec<usize>)> = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let Some(read) = &readings[i] else { continue };
            if read.edges[side].iter().all(Option::is_none) {
                continue;
            }
            let pen = font.pen_of(font.glyph(name)?).width;
            let tolerance = pen * 0.1;
            let found = classes.iter_mut().find(|(founder, founder_pen, _)| {
                (*founder_pen - pen).abs() <= tolerance
                    && readings[*founder]
                        .as_ref()
                        .is_some_and(|f| reads_alike(&zones, f, read, side, tolerance))
            });
            match found {
                Some((_, _, members)) => members.push(i),
                None => classes.push((i, pen, vec![i])),
            }
        }
        let inked = |i: &usize| {
            readings[*i]
                .as_ref()
                .map_or(0, |r| r.edges[side].iter().filter(|e| e.is_some()).count())
        };
        sides.push(
            classes
                .into_iter()
                .map(|(_, _, mut members)| {
                    members.sort_by_key(inked);
                    members.into_iter().map(|i| names[i].to_owned()).collect()
                })
                .collect(),
        );
    }
    let right = sides.pop().unwrap_or_default();
    let left = sides.pop().unwrap_or_default();
    Ok(KernClasses { left, right })
}

/// Whether two readings' `side`s (0, the right side: the glyph on the left
/// of a pair; 1, the left side) measure alike for kerning. They must be of
/// one class kind (see [`class_kind`]). They must show, within `tolerance`,
/// the same white, open and as a pocket, on every row that the measure
/// reads white on for them: the x-height zone for a lowercase letter, both
/// zones for a capital. What the white never covers (an accent over the
/// zone, a descender under it) may differ. The run reads the members again
/// for the pairs where it matters. A mark of punctuation is compared on
/// every row of its edge.
fn reads_alike(
    zones: &[(usize, usize); 2],
    a: &Measured,
    b: &Measured,
    side: usize,
    tolerance: f64,
) -> bool {
    let kind = a.kinds[side];
    if class_kind(kind) != class_kind(b.kinds[side]) {
        return false;
    }
    let near = |x: f64, y: f64| x == y || (x - y).abs() <= tolerance;
    if kind.punctuation || !kind.letter {
        let (ea, eb) = (&a.edges[side], &b.edges[side]);
        return ea.len() == eb.len()
            && ea.iter().zip(eb).all(|(x, y)| match (x, y) {
                (Some(x), Some(y)) => near(*x, *y),
                (None, None) => true,
                _ => false,
            });
    }
    let read: &[usize] = if kind.lower { &[0] } else { &[0, 1] };
    read.iter().all(|&zone| {
        let (from, to) = zones[zone];
        [(&a.white, &b.white), (&a.pocket, &b.pocket)]
            .iter()
            .all(|(wa, wb)| {
                let (wa, wb) = (&wa[zone][side], &wb[zone][side]);
                wa.len() == wb.len()
                    && (from..=to.min(wa.len().saturating_sub(1))).all(|i| near(wa[i], wb[i]))
            })
    })
}

/// The result of a class member's own pair beside a side, used to tell
/// whether its class's kern is good enough for it (see [`exception`]): the
/// kern that it would have as a side of its own, and the tightest kern that
/// keeps its ink from touching.
struct MemberKern {
    kern: Option<f64>,
    touching: f64,
}

/// [`MemberKern`] of `left` beside `right`, settled from the same stored
/// numbers, as [`kern_decided`] settles a pair. Some pairs are stored as
/// pairs that nothing pulls and whose ink never touches (see `kern_pairs`).
/// Where the member's class is kerned (`class_kerned`) and the pair was
/// stored that way, the code reads again how near its ink may come. A pair
/// stored that way has no kern of its own under any voice, but its class's
/// kern may still bring its ink together. A run that finds the pair stored
/// must see that, as a run that reads the pair does.
fn member_kern(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
    stems: &Stems,
    class_kerned: bool,
) -> Option<MemberKern> {
    if left.as_left().left_alone(right.as_right()).is_some() {
        return None;
    }
    let kind = pair_kind(m, font, left, right).ok()?;
    let share = pair_share(m, kind, left, right);
    let numbers = pair_numbers(m, font, left, right, stems);
    let kept_as_nothing = numbers.pull == 0.0
        && numbers.nearest == f64::NEG_INFINITY
        && numbers.touching == f64::NEG_INFINITY;
    let numbers = if class_kerned && kept_as_nothing {
        read_numbers(m, font, left, right, stems)
    } else {
        numbers
    };
    let wanted = -share * numbers.pull - m.figure_padding * figure_padding(m, left, right, stems);
    let settled = settle(
        wanted,
        numbers.nearest,
        numbers.touching,
        smallest_kern(m, left, right),
        shrink_from(m, kind, left, right),
        f64::from(font.metrics.upm),
    );
    Some(MemberKern {
        kern: settled.kern,
        touching: numbers.touching,
    })
}

/// The pair that a class member needs of its own beside a side, where its
/// class's kern (`class`; `None` for no pair, which is 0) is not good
/// enough. That is the case where the member's own kern (0 where it has
/// none) and the class's differ by `smallest` or more, or where the class's
/// kern would bring the member's ink together. The result is then the
/// member's own kern, or 0 where it has none. It is also 0 where the policy
/// leaves the member's pair alone and the class is kerned. `None` where the
/// class's kern is the member's. Then the table gives every member the kern
/// that it would get alone, except for values nearer each other than the
/// smallest kern kept. (A kern under the smallest is kept in reduced form,
/// so a member just under it and a class just over it differ by little.
/// Then the member reads its class's kern rather than a pair of its own.)
fn exception(own: Option<MemberKern>, class: Option<f64>, smallest: f64) -> Option<f64> {
    let Some(own) = own else {
        return class.map(|_| 0.0);
    };
    let kern = class.unwrap_or(0.0);
    let touches = kern < own.touching;
    let value = own.kern.unwrap_or(0.0);
    let differs = (value - kern).abs() >= smallest;
    (differs || touches)
        .then_some(value)
        .filter(|value| *value != kern)
}

/// The kerning that a pair wants: its kind's fraction of the pull. The pull
/// combines the white that the pair shows beyond what two of the font's
/// straight stems show, and the slack that it has to close up in. The
/// outlines may come no nearer anywhere, in any direction, than [`NEAREST`]
/// of the stems' own nearest approach.
/// `tightness` requests flat stems that far apart instead of the font's
/// own. `None` when either glyph has no outline, when the pair is one that
/// shipping fonts leave alone, or when it is already right.
pub fn kern_for(
    font: &Font,
    left: &Glyph,
    right: &Glyph,
    rule: &SpacingRule,
    tightness: Option<f64>,
) -> Result<Option<f64>> {
    kern_for_with(&KernModel::default(), font, left, right, rule, tightness)
}

/// [`kern_for`] under another model.
pub fn kern_for_with(
    m: &KernModel,
    font: &Font,
    left: &Glyph,
    right: &Glyph,
    rule: &SpacingRule,
    tightness: Option<f64>,
) -> Result<Option<f64>> {
    let m = &m.in_font(font, tightness)?;
    let (Some(l), Some(r)) = (measured(m, font, left)?, measured(m, font, right)?) else {
        return Ok(None);
    };
    let stems = Stems::of(m, font, rule, tightness)?;
    Ok(kern_between(m, font, &l, &r, &stems))
}

/// The kern that a pair wants, to the unit, as [`kern_reasons`] measures it:
/// the fraction of the pull, never tighter than the clearance allows, and
/// pushed apart where ink touches. A kerning table leaves out a kern under
/// the smallest worth keeping, because a table has a cost per pair. The
/// letters inside a ligature are placed once, in one glyph, so each pair
/// there takes what it wants. `None` when a glyph has no outline or the pair
/// is one that the policy leaves alone.
pub(crate) fn kern_wanted(
    font: &Font,
    left: &Glyph,
    right: &Glyph,
    rule: &SpacingRule,
) -> Result<Option<f64>> {
    let m = &KernModel::default().in_font(font, None)?;
    let (Some(l), Some(r)) = (measured(m, font, left)?, measured(m, font, right)?) else {
        return Ok(None);
    };
    let stems = Stems::of(m, font, rule, None)?;
    let why = kern_reasons(m, font, &l, &r, &stems, false);
    if let Some(pushed) = why.pushed {
        return Ok(Some(pushed));
    }
    Ok(why.wanted.map(|wanted| match why.tightest {
        Some(tightest) => wanted.max(tightest),
        None => wanted,
    }))
}

pub(crate) fn kern_between(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
    stems: &Stems,
) -> Option<f64> {
    kern_decided(m, font, left, right, stems).kern
}

/// What a kerning run needs of a pair: its kern, and the rule of the
/// policy that leaves it alone, if one does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Decided {
    pub(crate) policy: Option<KernPolicy>,
    pub(crate) kern: Option<f64>,
}

/// The kern of a pair as [`kern_reasons`] decides it, by arithmetic where
/// the pair was read before. The policy and the kind come from the two
/// glyphs. The numbers that need the rows to be read are the stored ones
/// (see [`pair_numbers`]). The kern is settled from them by the same
/// function that `kern_reasons` uses ([`settle`]). So a run that reads, a
/// run that only calculates, and an explanation cannot disagree. A change
/// of voice changes the fraction and nothing that is stored.
pub(crate) fn kern_decided(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
    stems: &Stems,
) -> Decided {
    let left_alone = |policy| Decided {
        policy: Some(policy),
        kern: None,
    };
    if let Some(policy) = left.as_left().left_alone(right.as_right()) {
        return left_alone(policy);
    }
    let kind = match pair_kind(m, font, left, right) {
        Ok(kind) => kind,
        Err(policy) => return left_alone(policy),
    };
    let share = pair_share(m, kind, left, right);
    let numbers = pair_numbers(m, font, left, right, stems);
    let wanted = -share * numbers.pull - m.figure_padding * figure_padding(m, left, right, stems);
    let settled = settle(
        wanted,
        numbers.nearest,
        numbers.touching,
        smallest_kern(m, left, right),
        shrink_from(m, kind, left, right),
        f64::from(font.metrics.upm),
    );
    Decided {
        policy: None,
        kern: settled.kern,
    }
}

/// The numbers of a pair that need the rows of both sides to be read. They
/// are stored by the two sides and the context that they are read in (see
/// `kern_pairs`), so they are read once, however often the voice changes.
/// Call this only for a pair that the policy kerns.
fn pair_numbers(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
    stems: &Stems,
) -> crate::kern_pairs::PairNumbers {
    // Where a kern of 0 is left out, a pair that nothing pulls and whose ink
    // never touches gets no kern under any voice, and is stored as such. But
    // a tabular figure's padding is closed whatever pulls (see
    // [`figure_padding`]), so such a pair keeps its numbers.
    let compact =
        smallest_kern(m, left, right) > 0.0 && !left.as_left().tabular && !right.as_right().tabular;
    crate::kern_pairs::numbers_of(stems.context, left.keys[0], right.keys[1], compact, || {
        read_numbers(m, font, left, right, stems)
    })
}

/// [`pair_numbers`], read off the two sides now: the pull as
/// [`kern_reasons`] reads it, and the kerns that the ink allows.
fn read_numbers(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
    stems: &Stems,
) -> crate::kern_pairs::PairNumbers {
    let (_, stem) = stem_for(m, font, left, right, stems);
    let pull = pull_parts(m, font, left, right, stems, false).map_or(0.0, |parts| parts.pull);
    let (nearest, touching) = clearance_kerns(m, left, right, &stem);
    crate::kern_pairs::PairNumbers {
        pull,
        nearest,
        touching,
    }
}

/// The tightest kerns that a pair's ink allows, `(nearest, touching)`.
/// `nearest` keeps the clearance (a fraction of the stems' own nearest
/// approach, anywhere, in any direction). `touching` separates ink that,
/// unkerned, overlaps or almost touches. (The kern that a clearance allows
/// only grows with the clearance. So a pair that the larger clearance
/// leaves room for is not read again for the smaller one.)
fn clearance_kerns(
    m: &KernModel,
    left: &Measured,
    right: &Measured,
    stem: &StemReference,
) -> (f64, f64) {
    let nearest = tightest_kern(left, right, m.nearest * stem.nearest);
    let touching = if nearest > 0.0 || m.touch >= m.nearest {
        tightest_kern(left, right, m.touch * stem.nearest)
    } else {
        nearest
    };
    (nearest, touching)
}

/// The result of settling a pair's kern.
struct Settled {
    /// The kern; `None` for a pair left alone.
    kern: Option<f64>,
    /// Whether touching ink was pushed apart.
    pushed: bool,
    /// Whether the kern that the pair wants would bring ink nearer than the
    /// clearance allows.
    held: bool,
    /// The kern that the pair would want if no ink were in the way.
    free: f64,
    /// Whether the kern was cut to the range that kerns are kept in.
    limited: bool,
    /// Whether the kern is under the smallest kept, and was kept in reduced
    /// form (see [`SHRINK_FROM`]).
    shrunk: bool,
}

/// A pair's kern, by arithmetic. The inputs are:
/// - what the pair wants (its fraction of the pull, as a kern);
/// - the tightest kern that keeps the clearance (`nearest`);
/// - the kern that separates touching ink (`touching`);
/// - the smallest kern worth keeping;
/// - the fraction of it above which a smaller kern is kept in reduced form
///   (`shrink_from`, see [`SHRINK_FROM`]).
///
/// This is the one place where a kern is settled, whoever asks for it.
fn settle(
    wanted: f64,
    nearest: f64,
    touching: f64,
    smallest: f64,
    shrink_from: f64,
    upm: f64,
) -> Settled {
    let kept = |kern: f64| kern.clamp(-0.3 * upm, 0.1 * upm);
    // The kern that the pair would want if no ink were in the way.
    let free = (wanted.min(0.0) / 5.0).round() * 5.0;
    if touching > 0.0 {
        // However small, this kern keeps ink apart, so it is rounded away
        // from the collision and always kept.
        let kern = (touching / 5.0).ceil() * 5.0;
        return Settled {
            kern: Some(kept(kern)),
            pushed: true,
            held: false,
            free,
            limited: kept(kern) != kern,
            shrunk: false,
        };
    }
    let held = wanted < nearest;
    // The kern before rounding, and rounded. A kern that the clearance limits
    // is rounded toward 0, so it never brings ink nearer than the clearance
    // allows.
    let raw = if held {
        nearest.min(0.0)
    } else {
        wanted.min(0.0)
    };
    let rounded = |kern: f64| {
        if held {
            (kern / 5.0).ceil() * 5.0
        } else {
            (kern / 5.0).round() * 5.0
        }
    };
    let whole = rounded(raw);
    let (kern, shrunk) = if !whole.is_finite() || whole.abs() >= smallest {
        (whole, false)
    } else {
        // Under the smallest: reduced, from nothing at `shrink_from` of the
        // smallest up to the whole smallest, so that the kern never jumps.
        let from = shrink_from * smallest;
        let over = (raw.abs() - from).max(0.0);
        let shrunk = if smallest > from {
            -smallest * over / (smallest - from)
        } else {
            0.0
        };
        (rounded(shrunk), true)
    };
    // A kern reduced to nothing is no kern. A kern of 0 that the smallest
    // allows (a smallest of 0, in a lab) is kept as before.
    if !kern.is_finite() || (shrunk && kern == 0.0) {
        return Settled {
            kern: None,
            pushed: false,
            held,
            free,
            limited: false,
            shrunk: false,
        };
    }
    Settled {
        kern: Some(kept(kern)),
        pushed: false,
        held,
        free,
        limited: kept(kern) != kern,
        shrunk,
    }
}

/// The kern that a pair gets, and everything that decided it, read off the
/// two sides now. An explanation is built on this. The kern is settled by
/// the same function that a kerning run uses ([`settle`], see
/// [`kern_decided`]), from the numbers that the run stores. With `whole`,
/// the white is read even where it decides nothing (see [`pull_parts`]).
/// The kern is the same either way.
pub(crate) fn kern_reasons(
    m: &KernModel,
    font: &Font,
    left: &Measured,
    right: &Measured,
    stems: &Stems,
    whole: bool,
) -> KernReasons {
    if let Some(policy) = left.as_left().left_alone(right.as_right()) {
        return KernReasons::left_alone(policy);
    }
    let upm = f64::from(font.metrics.upm);
    let (_, stem) = stem_for(m, font, left, right, stems);
    let mut why = KernReasons::unread();
    let (wanted, parts_kind) = {
        let parts = match pull_parts(m, font, left, right, stems, whole) {
            Ok(parts) => parts,
            Err(policy) => return KernReasons::left_alone(policy),
        };
        let share = pair_share(m, parts.kind, left, right);
        why.kind = Some(parts.kind);
        why.slack = Some(parts.slack);
        why.slack_needed = parts.slack_needed;
        why.white = parts.white;
        why.near = parts.near;
        why.open = parts.open;
        why.near_floor = parts.near_floor;
        why.white_area = parts.white_area;
        why.depth = parts.depth;
        why.pull = Some(parts.pull);
        why.share = Some(share);
        (-share * parts.pull, parts.kind)
    };
    let padding = figure_padding(m, left, right, stems);
    why.padding = (padding > 0.0).then_some(padding);
    let wanted = wanted - m.figure_padding * padding;
    why.wanted = Some(wanted);
    // Our kern never brings ink nearer than a fraction of the stems' nearest
    // approach, anywhere, in any direction. It pushes a pair apart only
    // where its ink, unkerned, overlaps or almost touches. Nearness that the
    // designer spaced is intended.
    let (nearest, touching) = clearance_kerns(m, left, right, &stem);
    why.clearance = Some(m.nearest * stem.nearest);
    why.tightest = nearest.is_finite().then_some(nearest);
    why.touch = Some(m.touch * stem.nearest);
    let smallest = smallest_kern(m, left, right);
    why.smallest = Some(smallest);
    let settled = settle(
        wanted,
        nearest,
        touching,
        smallest,
        shrink_from(m, parts_kind, left, right),
        upm,
    );
    why.limited = settled.limited;
    why.kern = settled.kern;
    if settled.pushed {
        why.pushed = Some(touching);
        why.decided = KernDecision::PushedApart;
        return why;
    }
    if settled.kern.is_none() {
        // Left alone. The clearance decided only if the kern that the pair
        // wanted was itself worth keeping. Otherwise, whatever made it want
        // so little decided.
        let wanted_enough = settled.free.is_finite() && settled.free.abs() >= smallest;
        let two_tabular = left.as_left().tabular && right.as_right().tabular;
        why.decided = if settled.held && wanted_enough {
            KernDecision::HeldByClearance
        } else if two_tabular && why.padding.is_none() {
            KernDecision::KeepsItsWidth
        } else if why.pull == Some(0.0) && why.padding.is_none() {
            match (why.slack, why.slack_needed) {
                (Some(slack), Some(needed)) if slack >= needed && slack > 0.0 => {
                    KernDecision::WhiteNoGreater
                }
                (Some(slack), Some(_)) if slack > 0.0 => KernDecision::SlackUnderGate,
                _ => KernDecision::NoSlack,
            }
        } else if why.share == Some(0.0) {
            KernDecision::NoShare
        } else {
            KernDecision::UnderDeadband
        };
        return why;
    }
    why.decided = if settled.shrunk {
        KernDecision::ShrunkUnderDeadband
    } else if settled.held {
        KernDecision::HeldByClearance
    } else {
        KernDecision::KernedAsWanted
    };
    why
}

/// The rule that keeps `glyph` out of kerning altogether (a figure, a
/// combining mark, a joined form, an emoji, a symbol, a letter under a
/// headline). The whole-font run and an edit's re-kern never pair such a
/// glyph. `None` for a glyph that is kerned.
pub(crate) fn never_kerned(font: &Font, glyph: &Glyph) -> Option<KernPolicy> {
    Kind::of(font, glyph).never_kerned()
}

/// The steps that the measure goes through for each of `pairs` under `m`,
/// with the white read for every pair (see [`kern_reasons`]) and every
/// glyph read once. `None` where a glyph is missing or has no outline. This
/// serves an explanation and a lab: the slack, what the white calls for,
/// and the pull before any fraction, pair by pair.
pub fn explain_pairs_with(
    m: &KernModel,
    font: &Font,
    pairs: &[(String, String)],
    tightness: Option<f64>,
) -> Result<Vec<Option<KernReasons>>> {
    of_pairs(m, font, pairs, tightness, |m, l, r, stems| {
        Some(kern_reasons(m, font, l, r, stems, true))
    })
}

/// One automatic kerning run as a list of ops. The whole font is kerned by
/// class (glyphs whose edges measure the same share one measurement), or
/// just the pairs in `pairs_text`. The run first replaces the previous
/// run's pairs and classes, so repeating it is idempotent. A pair kerned by
/// hand is never replaced: it is carried to the new classes and reported as
/// kept. Empty ops mean that nothing needed kerning.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AutoKern {
    pub ops: Vec<Op>,
    /// The pairs that got a kern, as (left, right, value), for reporting.
    pub kerned: Vec<(String, String, f64)>,
    /// The pairs kerned by hand that the run left as they were, under the
    /// names that they have after the run.
    pub kept: Vec<(String, String, f64)>,
    /// The pairs of a typed text that the kerning policy never kerns, with
    /// the rule that leaves each alone (a figure, a symbol, two marks, a
    /// glyph without an outline). They are reported, so that a typed pair
    /// that got no kern is not mistaken for one that needed none. Empty for a
    /// whole-font run, which pairs only what the policy kerns.
    pub left_alone: Vec<(String, String, KernPolicy)>,
    /// Over the whole font, the glyphs set full width (ideographs and the
    /// marks of Han text) that the run left out. Also the pairs with one of
    /// them beside another glyph that the run reads. Han text is set solid
    /// on the em, so none of these is kerned (see [`KernPolicy::Ideographs`]).
    pub full_width: FullWidthLeftOut,
    pub pairs: usize,
    pub groups: usize,
    pub removed: usize,
}

/// What a whole-font kerning run left out because Han text is set solid:
/// see [`AutoKern::full_width`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, schemars::JsonSchema)]
pub struct FullWidthLeftOut {
    /// Ideographs and marks of Han text with an outline.
    pub glyphs: usize,
    /// Pairs that hold one of them: beside each other, and beside every
    /// glyph that the run kerns.
    pub pairs: usize,
}

/// `work` for each of `0..count`, on as many threads as the machine has
/// (one where there is one item, or one core). Each thread takes the next
/// item not yet taken, so a slow item does not hold the others back. The
/// results come back in item order, so the outcome is the same whatever
/// the threads did first. A panic on a thread is a panic here.
fn on_threads<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(count);
    if threads <= 1 {
        return (0..count).map(work).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut done: Vec<(usize, T)> = Vec::with_capacity(count);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let item = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if item >= count {
                            break mine;
                        }
                        mine.push((item, work(item)));
                    }
                })
            })
            .collect();
        for worker in workers {
            match worker.join() {
                Ok(mine) => done.extend(mine),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
    });
    done.sort_by_key(|(item, _)| *item);
    done.into_iter().map(|(_, result)| result).collect()
}

fn set_kern(left: String, right: String, value: Option<f64>, by_hand: bool) -> Op {
    Op::SetKern {
        left,
        right,
        value,
        by_hand,
    }
}

/// What `kern auto` does, as a batch of ops ready for either surface to
/// apply in one undo step. It runs in the font's effective voice: the one
/// set on it, or else one fitted from its hand pairs, or else the measure's
/// own. A `tightness` of `None` measures against the font's own stems; a
/// number measures against flat stems that far apart. Over the whole font
/// (no `pairs_text`), the run also keeps the kerning up to date with the
/// shapes from then on (see [`crate::auto_kerning`]). The pairs of a text
/// are a one-off.
pub fn auto_kern(
    font: &Font,
    tightness: Option<f64>,
    pairs_text: Option<&str>,
) -> Result<AutoKern> {
    let (model, _, _) = effective_model(font)?;
    match pairs_text {
        Some(_) => auto_kern_with(&model, font, tightness, pairs_text),
        None => {
            let run = crate::model::AutoKerning::new(tightness, false, &[]);
            Ok(crate::auto_kerning::auto_kern_run(&model, font, &run)?.kerning)
        }
    }
}

/// [`auto_kern`] under another model.
pub fn auto_kern_with(
    m: &KernModel,
    font: &Font,
    tightness: Option<f64>,
    pairs_text: Option<&str>,
) -> Result<AutoKern> {
    let rule = SpacingRule {
        tightness: tightness.unwrap_or(SpacingRule::default().tightness),
        ..Default::default()
    };
    let candidates: Option<Vec<(String, String)>> = match pairs_text {
        Some(text) => {
            let layout = layout_text(font, text);
            Some(
                layout
                    .glyphs
                    .windows(2)
                    .filter_map(|w| Some((w[0].glyph.clone()?, w[1].glyph.clone()?)))
                    .collect(),
            )
        }
        None => None,
    };
    let value_of =
        |left: &str, right: &str| font.kerning.get(left).and_then(|r| r.get(right)).copied();
    // Every glyph is read once, and every pair is arithmetic on those
    // readings.
    let m = &m.in_font(font, tightness)?;
    let stems = Stems::of(m, font, &rule, tightness)?;
    let mut reads: std::collections::HashMap<String, Option<Measured>> =
        std::collections::HashMap::new();
    // What the measure decides for a pair, and what decided it; `None` where
    // a glyph has no outline.
    let mut reasons_of = |left: &str, right: &str| -> Result<Option<Decided>> {
        for name in [left, right] {
            if !reads.contains_key(name) {
                reads.insert(name.to_owned(), measured(m, font, font.glyph(name)?)?);
            }
        }
        Ok(match (&reads[left], &reads[right]) {
            (Some(l), Some(r)) => Some(kern_decided(m, font, l, r, &stems)),
            _ => None,
        })
    };
    let mut ops = Vec::new();
    let mut kerned = Vec::new();
    let mut kept = Vec::new();
    let mut left_alone = Vec::new();
    let mut full_width = FullWidthLeftOut::default();
    let mut pairs = 0usize;
    let mut groups = 0usize;
    let mut removed = 0usize;
    match candidates {
        // A typed text is kerned pair by pair.
        Some(candidates) => {
            let mut seen = std::collections::BTreeSet::new();
            for (left, right) in candidates {
                if !seen.insert((left.clone(), right.clone())) {
                    continue;
                }
                if font.kerned_by_hand(&left, &right) {
                    if let Some(v) = value_of(&left, &right) {
                        kept.push((left, right, v));
                    }
                    continue;
                }
                // A space between typed pairs separates them: no pair.
                let space = |name: &str| {
                    font.glyphs.get(name).is_some_and(|g| {
                        !g.unicodes.is_empty() && g.unicodes.iter().all(|c| c.is_whitespace())
                    })
                };
                if space(&left) || space(&right) {
                    continue;
                }
                // The policy that the whole-font run pairs glyphs by applies
                // to a typed pair too, and a pair that it leaves alone is
                // named.
                let why = reasons_of(&left, &right)?;
                let policy = match &why {
                    Some(why) => why.policy,
                    None => Some(KernPolicy::NoOutline),
                };
                if let Some(policy) = policy {
                    left_alone.push((left, right, policy));
                } else if let Some(value) = why.and_then(|why| why.kern) {
                    pairs += 1;
                    kerned.push((left.clone(), right.clone(), value));
                    ops.push(set_kern(left, right, Some(value), false));
                }
            }
        }
        // The whole font is kerned by class.
        None => {
            // Every pair that the font needs is requested from here on. So
            // the stored numbers of pairs that it no longer has can be
            // discarded (see `kern_pairs`).
            crate::kern_pairs::whole_run_begins(stems.context);
            let names: Vec<&str> = font
                .ordered_glyphs()
                .filter(|g| !g.outline.is_empty())
                .filter(|g| Kind::of(font, g).kerned())
                .map(|g| g.name.as_str())
                .collect();
            let han = font
                .ordered_glyphs()
                .filter(|g| !g.outline.is_empty() && font.full_width(g))
                .count();
            full_width = FullWidthLeftOut {
                glyphs: han,
                pairs: han * han + 2 * han * names.len(),
            };
            let is_class = |side: &str| {
                side.starts_with(KERN_GROUP_LEFT) || side.starts_with(KERN_GROUP_RIGHT)
            };
            // Earlier automatic kerning is removed first: this run replaces
            // it. Pairs kerned by hand stay.
            let kerned_names: std::collections::HashSet<&str> = names.iter().copied().collect();
            for (left, rights) in &font.kerning {
                for right in rights.keys() {
                    let automatic = |side: &str| is_class(side) || kerned_names.contains(side);
                    if automatic(left) && automatic(right) && !font.kerned_by_hand(left, right) {
                        removed += 1;
                        ops.push(set_kern(left.clone(), right.clone(), None, false));
                    }
                }
            }
            // The old classes are removed with the old pairs.
            for name in font.groups.keys() {
                if is_class(name) {
                    ops.push(Op::SetGroup {
                        name: name.clone(),
                        members: Vec::new(),
                    });
                }
            }
            // Every kerned glyph is read once, on as many threads as the
            // machine has. The classes are gathered from the readings. The
            // members of a class are read again only for the pairs where their
            // own ink may set them apart from it (the exceptions).
            let readings = read_all(m, font, &names)?;
            let classes = gather_classes(font, &names, &readings)?;
            for (name, read) in names.iter().zip(readings) {
                reads.insert((*name).to_owned(), read);
            }
            let side_name = |prefix: &str, class: &[String]| {
                if class.len() > 1 {
                    format!("{prefix}{}", class[0])
                } else {
                    class[0].clone()
                }
            };
            for (prefix, classes) in [
                (KERN_GROUP_LEFT, &classes.left),
                (KERN_GROUP_RIGHT, &classes.right),
            ] {
                for class in classes.iter().filter(|c| c.len() > 1) {
                    groups += 1;
                    ops.push(Op::SetGroup {
                        name: side_name(prefix, class),
                        members: class.clone(),
                    });
                }
            }
            // A hand pair on an old class follows every member of it. It goes
            // onto each new class that holds only old members. It goes onto
            // the member itself where its new class also holds glyphs that
            // the person never kerned. So the value reaches exactly the
            // glyphs that it reached before.
            let carried = |side: &str, prefix: &str, new: &[Vec<String>]| -> Vec<String> {
                if !is_class(side) {
                    return vec![side.to_owned()];
                }
                let Some(members) = font.groups.get(side) else {
                    return vec![side.to_owned()];
                };
                let mut sides: Vec<String> = Vec::new();
                for member in members {
                    let name = match new.iter().find(|c| c.contains(member)) {
                        Some(class) if class.iter().all(|g| members.contains(g)) => {
                            side_name(prefix, class)
                        }
                        _ => member.clone(),
                    };
                    if !sides.contains(&name) {
                        sides.push(name);
                    }
                }
                sides
            };
            let mut by_hand = std::collections::BTreeSet::new();
            for (left, rights) in &font.hand_kerning {
                for right in rights {
                    let Some(value) = value_of(left, right) else {
                        continue;
                    };
                    let new_lefts = carried(left, KERN_GROUP_LEFT, &classes.left);
                    let new_rights = carried(right, KERN_GROUP_RIGHT, &classes.right);
                    let unchanged = new_lefts.len() == 1
                        && new_rights.len() == 1
                        && (&new_lefts[0], &new_rights[0]) == (left, right);
                    if !unchanged {
                        ops.push(set_kern(left.clone(), right.clone(), None, false));
                    }
                    for new_left in &new_lefts {
                        for new_right in &new_rights {
                            if !unchanged {
                                ops.push(set_kern(
                                    new_left.clone(),
                                    new_right.clone(),
                                    Some(value),
                                    true,
                                ));
                            }
                            by_hand.insert((new_left.clone(), new_right.clone()));
                            kept.push((new_left.clone(), new_right.clone(), value));
                        }
                    }
                }
            }
            let named = |prefix: &str, classes: &[Vec<String>]| -> Vec<String> {
                classes.iter().map(|c| side_name(prefix, c)).collect()
            };
            let read_of = |classes: &[Vec<String>]| -> Vec<Option<&Measured>> {
                classes
                    .iter()
                    .map(|c| reads.get(&c[0]).and_then(Option::as_ref))
                    .collect()
            };
            let left_names = named(KERN_GROUP_LEFT, &classes.left);
            let right_names = named(KERN_GROUP_RIGHT, &classes.right);
            let (left_reads, right_reads) = (read_of(&classes.left), read_of(&classes.right));
            let mut hand_rights: std::collections::HashMap<&str, std::collections::HashSet<&str>> =
                std::collections::HashMap::new();
            for (l, r) in &by_hand {
                hand_rights
                    .entry(l.as_str())
                    .or_default()
                    .insert(r.as_str());
            }
            // The right sides that can be read, and the key that each is
            // stored by.
            let rights: Vec<(&String, &Measured)> = right_names
                .iter()
                .zip(&right_reads)
                .filter_map(|(name, read)| Some((name, (*read)?)))
                .collect();
            let right_keys: Vec<u64> = rights.iter().map(|(_, read)| read.keys[1]).collect();
            let every: Vec<usize> = (0..rights.len()).collect();
            // Each row of left sides is kerned on its own, on as many
            // threads as the machine has, and the rows are put back in
            // order. So the ops are the same, in the same order, whatever the
            // threads do.
            let rows = on_threads(left_names.len(), |row| -> Vec<(usize, f64)> {
                let (left_name, Some(left)) = (&left_names[row], left_reads[row]) else {
                    return Vec::new();
                };
                let by_hand = hand_rights.get(left_name.as_str());
                // Where the whole row was read before, only its pairs that
                // have numbers are requested: every other pair gets no kern
                // under any voice (see `kern_pairs`). Otherwise each pair is
                // read, including the ones set by hand and the ones that the
                // policy leaves alone. So the whole row is known from then on.
                let known =
                    crate::kern_pairs::pulled_beside(stems.context, left.keys[0], &right_keys);
                let mut kerns = Vec::new();
                for at in known.as_ref().unwrap_or(&every) {
                    let (right_name, right) = rights[*at];
                    let set_by_hand =
                        by_hand.is_some_and(|rights| rights.contains(right_name.as_str()));
                    if set_by_hand && known.is_some() {
                        continue;
                    }
                    let decided = kern_decided(m, font, left, right, &stems);
                    if known.is_none() && decided.policy.is_some() {
                        crate::kern_pairs::keep_nothing(stems.context, left.keys[0], right.keys[1]);
                    }
                    if set_by_hand {
                        continue;
                    }
                    if let Some(value) = decided.kern {
                        kerns.push((*at, value));
                    }
                }
                kerns
            });
            let rows_kept = rows;
            for (left_name, row) in left_names.iter().zip(rows_kept.iter().cloned()) {
                for (at, value) in row {
                    let right_name = rights[at].0;
                    pairs += 1;
                    kerned.push((left_name.clone(), right_name.clone(), value));
                    ops.push(set_kern(
                        left_name.clone(),
                        right_name.clone(),
                        Some(value),
                        false,
                    ));
                }
            }
            // The members of a class kern as its first member, the plainest,
            // wherever their own ink does not set them apart from it. An
            // accent over a letter or a descender under it is ink that the
            // white never reads, so the class holds such members. Each member
            // is read against every side on the other side of the pair, for
            // the pairs where that ink matters (an acute under T's bar, a
            // comma beside a descender). Where the member's own kern differs
            // from the class's by the smallest kern kept or more, it gets its
            // own pair. Pairs set by hand on the class or the member belong
            // to the person.
            let class_values: std::collections::HashMap<(usize, usize), f64> = rows_kept
                .iter()
                .enumerate()
                .flat_map(|(row, kerns)| kerns.iter().map(move |(at, v)| ((row, *at), *v)))
                .collect();
            let reading = |name: &str| reads.get(name).and_then(Option::as_ref);
            let hand = |left: &str, right: &str| {
                hand_rights
                    .get(left)
                    .is_some_and(|rights| rights.contains(right))
            };
            // As the left glyph: each member beside every right side.
            let left_members: Vec<(usize, &String)> = classes
                .left
                .iter()
                .enumerate()
                .flat_map(|(row, class)| class.iter().skip(1).map(move |g| (row, g)))
                .collect();
            let left_exceptions = on_threads(left_members.len(), |k| -> Vec<(usize, f64)> {
                let (row, member) = left_members[k];
                let Some(mine) = reading(member) else {
                    return Vec::new();
                };
                let mut out = Vec::new();
                for (at, (right_name, right)) in rights.iter().enumerate() {
                    if hand(&left_names[row], right_name) || hand(member, right_name) {
                        continue;
                    }
                    let class = class_values.get(&(row, at)).copied();
                    let own = member_kern(m, font, mine, right, &stems, class.is_some());
                    if let Some(v) = exception(own, class, smallest_kern(m, mine, right)) {
                        out.push((at, v));
                    }
                }
                out
            });
            for ((_, member), row) in left_members.iter().zip(left_exceptions) {
                for (at, value) in row {
                    let right_name = rights[at].0;
                    pairs += 1;
                    kerned.push(((*member).clone(), right_name.clone(), value));
                    ops.push(set_kern(
                        (*member).clone(),
                        right_name.clone(),
                        Some(value),
                        false,
                    ));
                }
            }
            // As the right glyph: each member beside every left side.
            let place: std::collections::HashMap<&str, usize> = rights
                .iter()
                .enumerate()
                .map(|(at, (name, _))| (name.as_str(), at))
                .collect();
            let right_members: Vec<(usize, &String)> = classes
                .right
                .iter()
                .zip(&right_names)
                .filter_map(|(class, name)| Some((*place.get(name.as_str())?, class)))
                .flat_map(|(at, class)| class.iter().skip(1).map(move |g| (at, g)))
                .collect();
            let right_exceptions = on_threads(right_members.len(), |k| -> Vec<(usize, f64)> {
                let (at, member) = right_members[k];
                let Some(mine) = reading(member) else {
                    return Vec::new();
                };
                let mut out = Vec::new();
                for (row, (left_name, left)) in left_names.iter().zip(&left_reads).enumerate() {
                    let Some(left) = left else { continue };
                    if hand(left_name, rights[at].0) || hand(left_name, member) {
                        continue;
                    }
                    let class = class_values.get(&(row, at)).copied();
                    let own = member_kern(m, font, left, mine, &stems, class.is_some());
                    if let Some(v) = exception(own, class, smallest_kern(m, left, mine)) {
                        out.push((row, v));
                    }
                }
                out
            });
            for ((_, member), row) in right_members.iter().zip(right_exceptions) {
                for (left_at, value) in row {
                    let left_name = &left_names[left_at];
                    pairs += 1;
                    kerned.push((left_name.clone(), (*member).clone(), value));
                    ops.push(set_kern(
                        left_name.clone(),
                        (*member).clone(),
                        Some(value),
                        false,
                    ));
                }
            }
        }
    }
    // A pair that joins as it stands meets at its anchors, and a kern on it
    // opens or crosses the join. A class can hold one letter that joins (ү)
    // beside one that does not (у), so every member is asked, by the classes
    // as this run leaves them.
    if crate::cursive::is_joined(font) {
        let mut classes_now: std::collections::HashMap<&str, &[String]> = font
            .groups
            .iter()
            .map(|(name, members)| (name.as_str(), members.as_slice()))
            .collect();
        for op in &ops {
            if let Op::SetGroup { name, members } = op {
                classes_now.insert(name.as_str(), members.as_slice());
            }
        }
        let joins = |left: &String, right: &String| {
            let members = |side: &String| match classes_now.get(side.as_str()) {
                Some(members) if !members.is_empty() => members.to_vec(),
                _ => vec![side.clone()],
            };
            crate::join_spacing::joins_as_it_stands(font, &members(left), &members(right))
        };
        let across: std::collections::HashSet<(String, String)> = kerned
            .iter()
            .filter(|(left, right, _)| joins(left, right))
            .map(|(left, right, _)| (left.clone(), right.clone()))
            .collect();
        if !across.is_empty() {
            let is_across =
                |left: &String, right: &String| across.contains(&(left.clone(), right.clone()));
            ops.retain(|op| {
                !matches!(op, Op::SetKern { left, right, value: Some(_), by_hand: false }
                    if is_across(left, right))
            });
            kerned.retain(|(left, right, _)| !is_across(left, right));
            pairs = kerned.len();
        }
    }
    Ok(AutoKern {
        ops,
        kerned,
        kept,
        left_alone,
        full_width,
        pairs,
        groups,
        removed,
    })
}

/// The change that clearing a pair makes, and whether it is a vote. A pair
/// kerned by hand goes back to what the measure gives it: the value and the
/// mark are removed. A pair that the measure kerned (itself, or through its
/// classes) is left at 0 *by hand*: the person saying "not this one". Every
/// later `kern auto` keeps that zero, and the voice fit reads it as a target
/// of 0, so the measure kerns that kind of pair less. Returns `(op, vote)`.
pub fn clear_pair_op(font: &Font, left: &str, right: &str) -> (Op, bool) {
    let direct = font.kerning.get(left).and_then(|r| r.get(right)).copied();
    let remove = || set_kern(left.to_owned(), right.to_owned(), None, false);
    if font.kerned_by_hand(left, right) {
        return (remove(), false);
    }
    // The kern that the pair would get with its own entry gone: its classes'
    // kern.
    let lookup = |l: &str, r: &str| font.kerning.get(l).and_then(|m| m.get(r)).copied();
    let class_of = |prefix: &str, glyph: &str| {
        font.groups
            .iter()
            .find(|(name, members)| name.starts_with(prefix) && members.iter().any(|m| m == glyph))
            .map(|(name, _)| name.as_str())
    };
    let (lg, rg) = (
        class_of(KERN_GROUP_LEFT, left),
        class_of(KERN_GROUP_RIGHT, right),
    );
    let through_classes = rg
        .and_then(|rg| lookup(left, rg))
        .or_else(|| lg.and_then(|lg| lookup(lg, right)))
        .or_else(|| lg.zip(rg).and_then(|(lg, rg)| lookup(lg, rg)))
        .unwrap_or(0.0);
    if direct.is_some_and(|v| v != 0.0) || through_classes != 0.0 {
        return (
            set_kern(left.to_owned(), right.to_owned(), Some(0.0), true),
            true,
        );
    }
    (remove(), false)
}

/// The change that a hand pair makes: the pair set by hand, and a note for
/// each pair of the same kind that it suggests should move (see
/// [`propagate_hand_pair`]). These are proposals, never silent changes.
/// There are no notes in a font whose kerning is kept up to date with its
/// shapes, in a voice fitted from the hand pairs. There the pair refits the
/// voice, and the pairs of its kind move with it, in the same change. One
/// batch, one undo. `actor` is who set the pair; `created` is the time, in
/// seconds.
pub fn hand_pair_ops(
    font: &Font,
    left: &str,
    right: &str,
    value: f64,
    actor: &str,
    created: u64,
) -> Result<(Vec<Op>, Vec<KernSuggestion>)> {
    use crate::model::{Note, NoteStatus, NoteTarget};
    // A side is a glyph, or a class of its side with members. A class name
    // from before the font was kerned again may be gone. A value set on it
    // would then reach nothing, without any warning.
    for (side, prefix, other) in [
        (left, KERN_GROUP_LEFT, KERN_GROUP_RIGHT),
        (right, KERN_GROUP_RIGHT, KERN_GROUP_LEFT),
    ] {
        let class = side.starts_with(prefix) || side.starts_with(other);
        if class && (side.starts_with(other) || font.groups.get(side).is_none_or(|m| m.is_empty()))
        {
            return Err(crate::Error::new(
                crate::ErrorCode::Validation,
                format!("`{side}` is not a kerning class this side of a pair can be set on"),
            )
            .with_hint(
                "Classes are found again whenever the font is kerned: run `loveletter kern check` for the sides as they are now (`loveletter group list` shows every class), or name the two glyphs to set that pair only.",
            ));
        }
    }
    // Where kerning is kept up to date with the shapes, in a voice fitted
    // from the hand pairs, the pair moves the voice and every pair of its
    // kind with it. So there is nothing left to propose.
    let follows = crate::auto_kerning::KerningState::of(font).follows();
    let suggestions = if follows && font.voice.is_none() {
        Vec::new()
    } else {
        propagate_hand_pair(font, left, right, value)?
    };
    let mut ops = vec![set_kern(
        left.to_owned(),
        right.to_owned(),
        Some(value),
        true,
    )];
    let shown = |side: &str| -> String {
        representative(font, side)
            .and_then(|g| font.glyphs.get(&g))
            .and_then(|g| g.unicodes.first().map(|c| c.to_string()))
            .unwrap_or_else(|| side.to_owned())
    };
    for (id, s) in (crate::notes::next_id(font)..).zip(suggestions.iter()) {
        let note = Note {
            id,
            author: "kern".to_owned(),
            created,
            text: format!(
                "{actor} set {}·{} to {value} by hand; {}·{} is a pair of the same kind and reads {}. The hand pair says {}: run `loveletter kern set {} {} {}`",
                shown(left),
                shown(right),
                shown(&s.left),
                shown(&s.right),
                s.now,
                s.suggested,
                s.left,
                s.right,
                s.suggested
            ),
            target: NoteTarget::TextRun {
                text: format!("{}{}", shown(&s.left), shown(&s.right)),
                glyphs: vec![s.left.clone(), s.right.clone()],
            },
            status: NoteStatus::Open,
            resolved_by: None,
            resolution: None,
        };
        note.validate()?;
        ops.push(Op::SetNote {
            id,
            note: Some(note),
        });
    }
    Ok((ops, suggestions))
}

// Why not the CLI or the UI: a reply shows only kern values, not the parts of the measure that
// made them: a mouth read as a counter, the clearance floor, the votes, the voice. The tests of
// whole templates (joins, headlines, marks, ideographs, emoji, hand pairs) repeat CLI tests.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::{Contour, Metrics, SvgPath};
    use crate::ops::apply;
    use crate::template;

    fn latin() -> Font {
        let t = template::builtin("latin-basic").unwrap();
        Font::from_template("Test", "Regular", Metrics::default(), Some(&t)).unwrap()
    }

    /// [`latin`] with every placeholder derived, made once for the tests of
    /// this module and then cloned. Deriving 737 glyphs takes seconds in a
    /// debug build, and a clone takes milliseconds.
    fn derived_latin() -> Font {
        static DERIVED: std::sync::OnceLock<Font> = std::sync::OnceLock::new();
        DERIVED
            .get_or_init(|| {
                let mut font = latin();
                let derive = crate::ops::derive_all_op(&font).unwrap();
                apply(&mut font, &derive).unwrap();
                font
            })
            .clone()
    }

    /// [`latin`] kerned once by `kern auto` (the plain run, no text), made
    /// once and then cloned. The run over 737 glyphs is the costliest step
    /// of these tests, and it is the same for each of them.
    fn kerned_latin() -> Font {
        static KERNED: std::sync::OnceLock<Font> = std::sync::OnceLock::new();
        KERNED
            .get_or_init(|| {
                let mut font = latin();
                run(&mut font, None);
                font
            })
            .clone()
    }

    /// A glyph drawn as `path`. Under a letter's name, it keeps the letter's
    /// code points. A made-up shape stands for a lowercase letter that no
    /// template draws, since only letters and marks of punctuation are
    /// kerned (the policy treats a glyph without a code point as a symbol).
    fn baked(font: &mut Font, name: &str, advance: f64, path: &str) {
        let unicodes = font
            .glyphs
            .get(name)
            .map(|g| g.unicodes.clone())
            .filter(|u| !u.is_empty())
            .or_else(|| {
                ('\u{0250}'..='\u{02af}')
                    .find(|c| !font.glyphs.values().any(|g| g.unicodes.contains(c)))
                    .map(|c| vec![c])
            })
            .unwrap_or_default();
        let mut g = Glyph::new(name, unicodes, advance);
        g.baked = true;
        g.outline = vec![Contour {
            path: SvgPath::new(path),
        }];
        font.insert_glyph(g);
    }

    fn kern(font: &Font, left: &str, right: &str) -> Option<f64> {
        let rule = SpacingRule::default();
        kern_for(
            font,
            font.glyph(left).unwrap(),
            font.glyph(right).unwrap(),
            &rule,
            None,
        )
        .unwrap()
    }

    // A whole word drawn as one glyph begins as its first letter and
    // ends as its last, and an alternate counts as its base. The CLI's e2e
    // has the template's f-ligatures, whose two ends are both lowercase,
    // and one alternate of a letter. A capitalised word, an alternate of a
    // mark and an alternate without a base need made-up glyphs.
    #[test]
    fn a_glyph_without_a_code_point_stands_for_its_outer_letters_or_its_base() {
        let mut font = latin();
        let mut word = Glyph::new("T_o", Vec::new(), 900.0);
        word.ligature_of = vec!["T".to_owned(), "o".to_owned()];
        word.baked = true;
        word.outline = vec![Contour {
            path: SvgPath::new("M 40 0 L 860 0 L 860 500 L 40 500 Z"),
        }];
        font.insert_glyph(word);
        let word = font.glyph("T_o").unwrap();
        let (ends, begins) = (Kind::of_side(&font, word, 0), Kind::of_side(&font, word, 1));
        assert!(begins.upper && !begins.lower, "it begins as T");
        assert!(ends.lower && !ends.upper, "it ends as o");
        assert!(begins.letter && ends.letter && Kind::of(&font, word).kerned());
        assert_eq!(stands_as(&font, word, 1).as_deref(), Some("T"));
        assert_eq!(stands_as(&font, word, 0).as_deref(), Some("o"));
        // A ligature with a part that is not a letter stays a symbol, and a
        // glyph with a code point of its own stands for itself.
        let mut arrow = Glyph::new("hyphen_o", Vec::new(), 900.0);
        arrow.ligature_of = vec!["hyphen".to_owned(), "o".to_owned()];
        font.insert_glyph(arrow);
        let arrow = font.glyph("hyphen_o").unwrap();
        assert_eq!(stands_as(&font, arrow, 0), None);
        assert_eq!(
            Kind::of(&font, arrow).never_kerned(),
            Some(KernPolicy::Symbol)
        );
        assert_eq!(stands_as(&font, font.glyph("o").unwrap(), 0), None);

        // An alternate counts as its base, on both sides. An alternate of a
        // figure, a symbol or a base that the font does not draw stays a
        // symbol.
        for name in ["o.alt", "period.alt", "one.alt", "nothing.alt"] {
            font.insert_glyph(Glyph::new(name, Vec::new(), 500.0));
        }
        let kind = |name: &str| Kind::of(&font, font.glyph(name).unwrap());
        for side in [0, 1] {
            assert_eq!(
                stands_as(&font, font.glyph("o.alt").unwrap(), side).as_deref(),
                Some("o")
            );
        }
        assert!(kind("o.alt").letter && kind("o.alt").lower && kind("o.alt").kerned());
        assert!(kind("period.alt").punctuation && kind("period.alt").tucks);
        assert_eq!(kind("one.alt").never_kerned(), Some(KernPolicy::Symbol));
        assert_eq!(kind("nothing.alt").never_kerned(), Some(KernPolicy::Symbol));
        // An alternate of a ligature of letters stands for what the ligature
        // stands for.
        font.insert_glyph(Glyph::new("T_o.alt", Vec::new(), 900.0));
        let alternate = font.glyph("T_o.alt").unwrap();
        assert_eq!(stands_as(&font, alternate, 1).as_deref(), Some("T"));
        assert_eq!(stands_as(&font, alternate, 0).as_deref(), Some("o"));
    }

    // No reply shows which sides count as serifed stems. The CLI's
    // e2e runs on the sans templates, where the rule has nothing to do.
    #[test]
    fn a_stem_with_serifs_is_read_as_its_stem_and_nothing_else_is() {
        let rows = |edge: &dyn Fn(usize) -> f64| -> Vec<Option<f64>> {
            (0..100).map(|i| Some(edge(i))).collect()
        };
        // A stem 60 from the edge with serifs 40 long at both ends.
        let serifed = rows(&|i| if !(5..95).contains(&i) { 20.0 } else { 60.0 });
        assert_eq!(serifed_stem(&serifed, 80.0, 50.0), Some(60.0));
        // The same stem with a bar instead: it reaches further than a serif.
        assert_eq!(serifed_stem(&serifed, 80.0, 30.0), None);
        // A bare stem has nothing to take off; a diagonal is not a stem.
        assert_eq!(serifed_stem(&rows(&|_| 60.0), 80.0, 50.0), None);
        assert_eq!(serifed_stem(&rows(&|i| i as f64), 80.0, 50.0), None);
        // No serifs in the font: no side is read as one.
        assert_eq!(serifed_stem(&serifed, 80.0, 0.0), None);
    }

    // The same, through the measure. A round letter beside a serifed
    // stem has only the serif's length to move in, and gets no kern for it.
    #[test]
    fn a_serif_makes_no_slack_for_a_round_neighbour() {
        let mut font = latin();
        // The font's stem letters, drawn with slab serifs 60 long, and a
        // round letter spaced as a serif face spaces one: its bowl is a
        // little nearer the edge than a stem stands.
        let stem = "M 60 0 L 60 40 L 120 40 L 120 460 L 60 460 L 60 500 L 260 500 \
                    L 260 460 L 200 460 L 200 40 L 260 40 L 260 0 Z";
        for name in ["l", "n", "i"] {
            baked(&mut font, name, 320.0, stem);
        }
        baked(
            &mut font,
            "bowl",
            500.0,
            "M 100 250 L 150 80 L 250 0 L 350 80 L 400 250 L 350 420 L 250 500 L 150 420 Z",
        );
        let rule = SpacingRule::default();
        let kern_under = |m: &KernModel| {
            kern_for_with(
                m,
                &font,
                font.glyph("l").unwrap(),
                font.glyph("bowl").unwrap(),
                &rule,
                None,
            )
            .unwrap()
        };
        let in_font = KernModel::default().in_font(&font, None).unwrap();
        assert_eq!(in_font.serif[0], 60.0);
        assert_eq!(kern_under(&KernModel::default()), None);
        // Read as it is drawn, the serif is room for the bowl, and the pair
        // is kerned: this is the false kern that the rule removes. (It is
        // small enough that the smallest kern kept would hide it too, so that
        // limit is set aside here.)
        let as_drawn = KernModel {
            serif_reach: 0.0,
            smallest: 0.0,
            smallest_latin: 0.0,
            ..KernModel::default()
        };
        let drawn = kern_under(&as_drawn);
        assert!(drawn.is_some_and(|k| k < 0.0), "{drawn:?}");
    }

    // What counts as a vote, and how much it counts. The CLI's e2e
    // covers one undone pair end to end.
    #[test]
    fn an_undone_auto_kern_is_one_vote_shared_by_its_pairs() {
        let mut font = latin();
        let auto = Op::Batch {
            label: Some("kern 2 pairs".into()),
            ops: vec![
                set_kern("A".into(), "V".into(), Some(-70.0), false),
                set_kern("T".into(), "o".into(), Some(-60.0), false),
            ],
        };
        let votes = kern_votes_of(&auto, &font);
        assert_eq!(votes.len(), 2);
        assert!(votes.iter().all(|v| v.weight == 0.5 && v.kept == 0.0));
        assert_eq!(votes[0].rejected, -70.0);
        // A pair that the person has since set by hand needs no vote.
        apply(
            &mut font,
            &set_kern("A".into(), "V".into(), Some(-40.0), true),
        )
        .unwrap();
        let votes = kern_votes_of(&auto, &font);
        assert_eq!(votes.len(), 1);
        assert_eq!((votes[0].left.as_str(), votes[0].weight), ("T", 1.0));
        // A change that did anything but kern by measure is not a vote.
        let edit = Op::Batch {
            label: None,
            ops: vec![
                Op::SetAdvance {
                    glyph: "T".into(),
                    advance: 600.0,
                },
                set_kern("T".into(), "o".into(), Some(-60.0), false),
            ],
        };
        assert!(kern_votes_of(&edit, &font).is_empty());
        let by_hand = set_kern("T".into(), "o".into(), Some(-60.0), true);
        assert!(kern_votes_of(&by_hand, &font).is_empty());
    }

    // What Clear turns into for each state of a pair. The CLI's e2e
    // takes one pair through these states.
    #[test]
    fn clearing_a_pair_is_a_vote_only_where_the_measure_kerned_it() {
        let mut font = latin();
        // Nothing there: a plain removal.
        assert_eq!(
            clear_pair_op(&font, "A", "V"),
            (set_kern("A".into(), "V".into(), None, false), false)
        );
        // Kerned by the measure: zero by hand.
        apply(
            &mut font,
            &set_kern("A".into(), "V".into(), Some(-70.0), false),
        )
        .unwrap();
        let (vote, is_vote) = clear_pair_op(&font, "A", "V");
        assert!(is_vote);
        assert_eq!(vote, set_kern("A".into(), "V".into(), Some(0.0), true));
        // That zero, cleared again, is a hand pair being removed.
        apply(&mut font, &vote).unwrap();
        assert_eq!(
            clear_pair_op(&font, "A", "V"),
            (set_kern("A".into(), "V".into(), None, false), false)
        );
    }

    #[test]
    fn the_fonts_own_stems_get_no_kern() {
        let font = latin();
        for (l, r) in [("n", "n"), ("l", "l"), ("H", "H"), ("n", "l")] {
            assert_eq!(kern(&font, l, r), None, "{l}{r}");
        }
    }

    #[test]
    fn an_open_wedge_kerns_tight_but_a_closed_mouth_keeps_its_white() {
        let mut font = latin();
        // A side that opens all the way up, like д's leg over its floor.
        baked(
            &mut font,
            "wedge",
            520.0,
            "M 40 0 L 480 0 L 480 500 L 400 500 Z",
        );
        // The same depth of white, closed above and below: a mouth, the
        // glyph's own counter, read only one pen deep.
        baked(
            &mut font,
            "mouth",
            520.0,
            "M 40 0 L 480 0 L 480 500 L 40 500 L 40 420 L 400 420 L 400 80 L 40 80 Z",
        );
        // After a round letter, as in о·д: the round side recedes where the
        // wedge's foot reaches out, so only the white decides.
        let wedge = kern(&font, "o", "wedge").unwrap();
        let mouth = kern(&font, "o", "mouth").unwrap_or(0.0);
        assert!(
            wedge <= -40.0,
            "an open wedge closes up: {wedge}, mouth {mouth}"
        );
        // The mouth is read one pen deep, and the open side a little deeper.
        // So the wedge closes further, but only as far as the cap allows.
        assert!(wedge < mouth, "wedge {wedge}, mouth {mouth}");
    }

    /// The nearest that two outlines come, in the plane, with `kern` applied.
    /// It compares every point of each flattened outline against every point
    /// of the other, the plain way, to check the row-by-row rule.
    fn distance(left: &Glyph, right: &Glyph, kern: f64) -> f64 {
        let points = |g: &Glyph, dx: f64| {
            let shift = |p: kurbo::Point| kurbo::Point::new(p.x + dx, p.y);
            let mut dense = Vec::new();
            let (mut start, mut last) = (kurbo::Point::ZERO, kurbo::Point::ZERO);
            // Every edge filled in every 2 units, each contour closed on
            // itself and never joined to the next.
            let edge = |a: kurbo::Point, b: kurbo::Point, dense: &mut Vec<kurbo::Point>| {
                let n = ((b - a).hypot() / 2.0).ceil().max(1.0) as usize;
                dense.extend((0..=n).map(|k| shift(a.lerp(b, k as f64 / n as f64))));
            };
            kurbo::flatten(outline(g).unwrap().iter(), 0.5, |el| match el {
                kurbo::PathEl::MoveTo(p) => (start, last) = (p, p),
                kurbo::PathEl::LineTo(p) => {
                    edge(last, p, &mut dense);
                    last = p;
                }
                kurbo::PathEl::ClosePath => {
                    edge(last, start, &mut dense);
                    last = start;
                }
                _ => {}
            });
            dense
        };
        let (l, r) = (points(left, 0.0), points(right, left.advance + kern));
        l.iter()
            .flat_map(|p| r.iter().map(move |q| (*p - *q).hypot()))
            .fold(f64::INFINITY, f64::min)
    }

    #[test]
    fn outlines_stay_apart_in_every_direction() {
        let font = latin();
        let m = KernModel::default();
        let m = m.in_font(&font, None).unwrap();
        let stems = stem_reference(&m, &font, true, None)
            .unwrap()
            .unwrap()
            .nearest;
        for (l, r) in [
            ("A", "V"),
            ("V", "A"),
            ("T", "o"),
            ("L", "T"),
            ("A", "T"),
            ("y", "j"),
        ] {
            let k = kern(&font, l, r).unwrap_or(0.0);
            let (gl, gr) = (font.glyph(l).unwrap(), font.glyph(r).unwrap());
            let before = distance(gl, gr, 0.0);
            // A kern never brings ink nearer than the floor. Where the
            // spacing alone left it nearer, the kern does not make it worse.
            let floor = (m.nearest * stems).min(before);
            assert!(
                distance(gl, gr, k) >= floor - 3.0,
                "{l}{r}: kern {k}, distance {} before {before}, floor {floor}",
                distance(gl, gr, k)
            );
        }
    }

    #[test]
    fn punctuation_never_slides_under_a_letter() {
        let mut font = latin();
        // A foot that reaches out under the baseline to the right, and a
        // comma that would fit beneath it.
        baked(
            &mut font,
            "footed",
            500.0,
            "M 40 -120 L 560 -120 L 560 -60 L 420 -60 L 420 500 L 340 500 L 340 -60 L 40 -60 Z",
        );
        let mut comma = Glyph::new("comma", vec![','], 200.0);
        comma.baked = true;
        comma.outline = vec![Contour {
            path: SvgPath::new("M 40 -180 L 120 -180 L 120 -80 L 40 -80 Z"),
        }];
        font.insert_glyph(comma);
        let k = kern(&font, "footed", "comma").unwrap();
        assert!(k > 0.0, "the comma is pushed out, not tucked: {k}");
        // Clear of the foot at every height: the comma starts right of it.
        assert!(500.0 + k + 40.0 >= 560.0, "{k}");
    }

    fn run(font: &mut Font, text: Option<&str>) -> AutoKern {
        let auto = auto_kern(font, None, text).unwrap();
        for op in &auto.ops {
            apply(font, op).unwrap();
        }
        auto
    }

    fn set(font: &mut Font, left: &str, right: &str, value: f64) {
        let op = Op::SetKern {
            left: left.into(),
            right: right.into(),
            value: Some(value),
            by_hand: true,
        };
        apply(font, &op).unwrap();
    }

    #[test]
    fn a_hand_pair_is_kept_by_the_next_run() {
        let mut font = kerned_latin();
        set(&mut font, "T", "o", -10.0);
        let auto = run(&mut font, None);
        assert_eq!(font.kerning["T"]["o"], -10.0);
        assert!(font.kerned_by_hand("T", "o"));
        assert!(auto.kept.contains(&("T".into(), "o".into(), -10.0)));
        // A run over a text leaves it too, and reports that.
        let auto = run(&mut font, Some("To"));
        assert_eq!(font.kerning["T"]["o"], -10.0);
        assert_eq!(auto.kept, vec![("T".into(), "o".into(), -10.0)]);
        // Removing the pair clears the mark.
        let op = Op::SetKern {
            left: "T".into(),
            right: "o".into(),
            value: None,
            by_hand: false,
        };
        apply(&mut font, &op).unwrap();
        assert!(!font.kerned_by_hand("T", "o"));
    }

    #[test]
    fn a_hand_pair_on_a_class_follows_its_first_member_into_the_new_class() {
        let mut font = kerned_latin();
        let (class, members) = font
            .groups
            .iter()
            .find(|(n, m)| n.starts_with(KERN_GROUP_LEFT) && m.len() > 1)
            .map(|(n, m)| (n.clone(), m.clone()))
            .unwrap();
        // The class under an older name, as an earlier run might have left
        // it.
        let old = format!("{KERN_GROUP_LEFT}older");
        for op in [
            Op::SetGroup {
                name: class.clone(),
                members: Vec::new(),
            },
            Op::SetGroup {
                name: old.clone(),
                members: members.clone(),
            },
        ] {
            apply(&mut font, &op).unwrap();
        }
        set(&mut font, &old, "o", -333.0);
        let auto = run(&mut font, None);
        let now = font
            .groups
            .iter()
            .find(|(n, m)| n.starts_with(KERN_GROUP_LEFT) && m.contains(&members[0]))
            .map(|(n, _)| n.clone())
            .unwrap_or_else(|| members[0].clone());
        assert_eq!(font.kerning[&now]["o"], -333.0);
        assert!(font.kerned_by_hand(&now, "o"));
        assert!(!font.kerning.contains_key(&old));
        assert!(auto.kept.contains(&(now, "o".into(), -333.0)));
    }

    /// A font seeded from a template with every placeholder accepted.
    fn derived(template: &str) -> Font {
        let t = template::builtin(template).unwrap();
        let mut font =
            Font::from_template("Test", "Regular", Metrics::default(), Some(&t)).unwrap();
        let op = crate::ops::derive_all_op(&font).unwrap();
        apply(&mut font, &op).unwrap();
        font
    }

    /// Every pair the run kerned, as (left member, right member, value).
    fn kerned_pairs(font: &Font) -> Vec<(String, String, f64)> {
        let members = |side: &str| -> Vec<String> {
            font.groups
                .get(side)
                .cloned()
                .unwrap_or_else(|| vec![side.to_owned()])
        };
        let mut out = Vec::new();
        for (l, rights) in &font.kerning {
            for (r, v) in rights {
                for lm in members(l) {
                    for rm in members(r) {
                        out.push((lm.clone(), rm, *v));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn a_joining_script_never_kerns_a_joined_form() {
        // Arabic: the isolated letters may kern with each other. A form that
        // has a join (beh.init, lam.medi, alef.fina) is never in the table,
        // so no kern can pull a join apart. `layout` of a joined word shows
        // this.
        let mut font = derived("arabic-basic");
        run(&mut font, None);
        for (l, r, _) in kerned_pairs(&font) {
            for name in [&l, &r] {
                let g = font.glyph(name).unwrap();
                assert!(
                    g.shaping.is_none_or(|s| !s.join_left && !s.join_right),
                    "{l}·{r} kerns a joined form"
                );
            }
        }
        let laid = crate::layout::layout_text(&font, "\u{628}\u{628}\u{628}\u{628}");
        assert!(laid.glyphs.iter().all(|g| g.kern == 0.0), "{laid:?}");
    }

    #[test]
    fn a_headline_script_leaves_its_letters_to_their_spacing() {
        // Devanagari: the headline joins the letters of a word, so no letter
        // pair is kerned; only punctuation and figures would be.
        let mut font = derived("devanagari-basic");
        run(&mut font, None);
        let letters: Vec<_> = kerned_pairs(&font)
            .into_iter()
            .filter(|(l, r, _)| {
                let alphabetic = |n: &str| {
                    font.glyph(n)
                        .unwrap()
                        .unicodes
                        .iter()
                        .any(|c| c.is_alphabetic())
                };
                alphabetic(l) && alphabetic(r)
            })
            .collect();
        assert!(letters.is_empty(), "{letters:?}");
    }

    #[test]
    fn marks_are_never_kerned_and_thai_bases_still_are() {
        for template in ["thai-basic", "lao-basic"] {
            let mut font = derived(template);
            run(&mut font, None);
            for (l, r, _) in kerned_pairs(&font) {
                for name in [&l, &r] {
                    assert!(
                        !font.glyph(name).unwrap().is_mark(),
                        "{template}: {l}·{r} kerns a mark"
                    );
                }
            }
        }
    }

    #[test]
    fn ideographs_and_their_punctuation_are_never_kerned() {
        let mut font = derived("cjk-basic");
        let auto = run(&mut font, None);
        assert_eq!(auto.pairs, 0, "{:?}", auto.kerned);
        // A full-width period drawn in the bottom left of its em. Han text
        // is set solid on the em grid, so the ideograph beside it does not
        // move into its empty half (that is the job of `halt`, not of the
        // kern table).
        let em = f64::from(font.metrics.upm);
        let mut period = Glyph::new("ideographicperiod", vec!['\u{3002}'], em);
        period.baked = true;
        period.outline = vec![Contour {
            path: SvgPath::new("M 60 20 L 220 20 L 220 180 L 60 180 Z"),
        }];
        font.insert_glyph(period);
        let ideograph = font
            .ordered_glyphs()
            .find(|g| g.unicodes.contains(&'\u{4e0b}'))
            .map(|g| g.name.clone())
            .unwrap();
        assert_eq!(kern(&font, "ideographicperiod", &ideograph), None);
        assert_eq!(kern(&font, &ideograph, "ideographicperiod"), None);
        assert_eq!(kern(&font, &ideograph, &ideograph), None);
    }

    #[test]
    fn emoji_are_never_kerned() {
        let mut font = derived("emoji-basic");
        let auto = run(&mut font, None);
        assert_eq!(auto.pairs, 0, "{:?}", auto.kerned);
    }

    #[test]
    fn a_hand_pair_on_a_class_keeps_every_member_when_the_class_splits() {
        // Нефтяночка's о·д: the hand pair was on a class that held Д and д.
        // The next run put them in different classes, and the value went to
        // Д alone.
        let mut font = kerned_latin();
        let firsts: Vec<String> = font
            .groups
            .iter()
            .filter(|(n, m)| n.starts_with(KERN_GROUP_LEFT) && m.len() > 1)
            .take(2)
            .map(|(_, m)| m[0].clone())
            .collect();
        assert_eq!(firsts.len(), 2);
        let old = format!("{KERN_GROUP_LEFT}older");
        apply(
            &mut font,
            &Op::SetGroup {
                name: old.clone(),
                members: firsts.clone(),
            },
        )
        .unwrap();
        set(&mut font, &old, "o", -333.0);
        run(&mut font, None);
        for member in &firsts {
            assert_eq!(
                crate::layout::kern_value(&font, member, "o"),
                -333.0,
                "{member} lost the hand value"
            );
        }
        // No pair that the person did not kern gets the value.
        let others = font
            .glyphs
            .keys()
            .filter(|g| !firsts.contains(g))
            .filter(|g| crate::layout::kern_value(&font, g, "o") == -333.0)
            .count();
        assert_eq!(others, 0);
    }

    // A voice scales each kind's fraction; the CLI shows only the
    // resulting kerns.
    #[test]
    fn a_voice_scales_each_kinds_share_and_the_plain_voice_leaves_them() {
        let m = KernModel::default();
        assert_eq!(m.voiced(&Voice::default()), m);
        let caps = m.voiced(&Voice {
            capitals: 2.0,
            ..Voice::default()
        });
        assert!((caps.share(PairKind::Capitals) - 2.0 * m.share(PairKind::Capitals)).abs() < 1e-9);
        assert_eq!(
            caps.share(PairKind::Lowercase),
            m.share(PairKind::Lowercase)
        );
        let marks = m.voiced(&Voice {
            punctuation: 0.5,
            ..Voice::default()
        });
        for kind in [PairKind::MarkLow, PairKind::MarkMid, PairKind::MarkHigh] {
            assert!((marks.share(kind) - 0.5 * m.share(kind)).abs() < 1e-9);
        }
        assert_eq!(marks.share(PairKind::Capitals), m.share(PairKind::Capitals));
        let none = m.voiced(&Voice {
            lower_capital: 0.0,
            ..Voice::default()
        });
        assert_eq!(none.share(PairKind::LowerCapital), 0.0);
    }

    // Where the effective voice comes from (set, learned from the
    // hand pairs, or plain) is decided here; the CLI only reports it.
    #[test]
    fn the_effective_voice_is_set_fitted_or_plain() {
        let mut font = latin();
        let (_, source) = effective_voice(&font).unwrap();
        assert_eq!(source, VoiceSource::Plain);
        font.voice = Some(Voice {
            capitals: 1.3,
            ..Voice::default()
        });
        let (voice, source) = effective_voice(&font).unwrap();
        assert_eq!(source, VoiceSource::Set);
        assert_eq!(voice.capitals, 1.3);
        font.voice = None;
        // The first hand pair that the measure pulls already teaches.
        let pairs = [("A", "V"), ("T", "o"), ("L", "T"), ("A", "T"), ("V", "A")];
        for (n, (l, r)) in pairs.iter().enumerate() {
            apply(
                &mut font,
                &Op::SetKern {
                    left: (*l).into(),
                    right: (*r).into(),
                    value: Some(-60.0),
                    by_hand: true,
                },
            )
            .unwrap();
            let (_, source) = effective_voice(&font).unwrap();
            assert!(
                matches!(source, VoiceSource::Fitted { pairs, .. } if pairs == n + 1),
                "{source:?}"
            );
        }
        assert_eq!(hand_pair_values(&font).len(), pairs.len());
    }

    // How far one hand pair moves the voice is arithmetic that no reply
    // states. It depends on the pair's fraction of the text against a
    // twentieth of its kind's, with a far target counting less. The CLI shows
    // the number that comes out.
    #[test]
    fn a_hand_pair_draws_its_kind_toward_itself_by_the_text_it_decides() {
        use crate::voice_learning::{VoiceLearning, lesson};
        let mut font = derived_latin();
        let plain = KernModel::default();
        let pair = [("T".to_owned(), "o".to_owned())];
        let (kind, pull) = pull_pairs(&plain, &font, &pair, None).unwrap()[0].unwrap();
        assert_eq!(kind, PairKind::CapitalLower);
        let own = plain.share(kind) * pull;
        assert!(own > 0.0);
        let set = |font: &mut Font, value: f64| {
            apply(
                font,
                &Op::SetKern {
                    left: "T".into(),
                    right: "o".into(),
                    value: Some(value),
                    by_hand: true,
                },
            )
            .unwrap();
        };
        // 1.4 times what the measure gives, near enough to count in full.
        // The number moves toward 1.4 by the pair's fraction of the text
        // against the prior's.
        set(&mut font, -1.4 * own);
        let taught = lesson(&font, &[], &VoiceLearning::DEFAULT);
        assert_eq!(taught.targets.len(), 1);
        let (w, prior) = (taught.weights[0], taught.priors[1]);
        assert!(w > 0.0 && prior > 0.0, "{taught:?}");
        let (voice, source) = effective_voice(&font).unwrap();
        assert!(
            matches!(source, VoiceSource::Fitted { pairs: 1, text: Some(t) } if t > 0.0),
            "{source:?}"
        );
        let drawn = (w * 1.4 + prior) / (w + prior);
        assert!(
            (voice.capital_lower - drawn).abs() <= 0.006,
            "{voice:?} {drawn}"
        );
        // A kind that nobody touched keeps the measure's own number.
        assert_eq!(voice.capitals, 1.0);
        assert_eq!(voice.lowercase, 1.0);
        // `kern voice fit` stores the same voice, so storing it changes
        // nothing.
        assert_eq!(fit_voice_with_votes(&font, &[]).unwrap().voice, voice);
        // A reference's table is fitted without drawing toward 1, and one
        // pair of a kind is too few for that fit.
        let targets = hand_pair_values(&font);
        assert_eq!(fit_voice(&font, &targets, None).unwrap().capital_lower, 1.0);
        // Three times the measure is far from the learned value. It counts
        // less than in full, so the number moves less than the plain
        // weighted mean would.
        set(&mut font, -3.0 * own);
        let (voice, _) = effective_voice(&font).unwrap();
        let in_full = (w * 3.0 + prior) / (w + prior);
        assert!(voice.capital_lower > 1.0, "{voice:?}");
        assert!(voice.capital_lower < in_full - 0.01, "{voice:?} {in_full}");
        // A zero is a vote against kerning the kind.
        set(&mut font, 0.0);
        let (voice, _) = effective_voice(&font).unwrap();
        assert!(voice.capital_lower < 1.0, "{voice:?}");
        // Counted the way that the voice learned before, one pair weighs
        // against three. So twice the measure moves the number a third of
        // the way.
        set(&mut font, -2.0 * own);
        let counted = learn_voice(&font, &[], &VoiceLearning::COUNTED).unwrap();
        let drawn = (2.0 + VOICE_PRIOR) / (1.0 + VOICE_PRIOR);
        assert!(
            (counted.voice.capital_lower - drawn).abs() <= 0.006,
            "{counted:?}"
        );
    }

    // Fitting on a font's own kerns recovers the voice that they were
    // made with. The CLI shows only the four numbers that come out.
    #[test]
    fn fitting_a_voice_on_kerns_made_with_one_finds_it_again() {
        let font = derived_latin();
        let wanted = Voice {
            capitals: 1.4,
            capital_lower: 0.6,
            ..Voice::default()
        };
        let m = KernModel::default().voiced(&wanted);
        let pairs: Vec<(String, String)> = [
            ("A", "V"),
            ("V", "A"),
            ("T", "o"),
            ("L", "T"),
            ("A", "T"),
            ("Y", "o"),
            ("T", "a"),
            ("P", "A"),
        ]
        .iter()
        .map(|(l, r)| ((*l).to_owned(), (*r).to_owned()))
        .collect();
        let made = kern_pairs_with(&m, &font, &pairs, None).unwrap();
        let targets: Vec<(String, String, f64)> = pairs
            .iter()
            .zip(&made)
            .filter_map(|((l, r), v)| Some((l.clone(), r.clone(), (*v)?)))
            .collect();
        assert!(targets.len() >= VOICE_FIT_MIN, "{targets:?}");
        let fitted = fit_voice(&font, &targets, None).unwrap();
        assert!(
            (fitted.capitals - wanted.capitals).abs() <= 0.2
                && (fitted.capital_lower - wanted.capital_lower).abs() <= 0.2,
            "{fitted:?}"
        );
        let plain = kern_pairs_with(&KernModel::default(), &font, &pairs, None).unwrap();
        let back =
            kern_pairs_with(&KernModel::default().voiced(&fitted), &font, &pairs, None).unwrap();
        let err = |ours: &[Option<f64>]| -> f64 {
            ours.iter()
                .zip(&made)
                .map(|(o, w)| (o.unwrap_or(0.0) - w.unwrap_or(0.0)).abs())
                .sum()
        };
        assert!(err(&back) < err(&plain), "{fitted:?}");
    }

    // Pairs in one configuration share a key, and a hand pair makes
    // proposals for the others. The CLI shows only the resulting notes.
    #[test]
    fn a_hand_pair_proposes_the_pairs_in_its_configuration() {
        let mut font = derived_latin();
        let auto = auto_kern(&font, None, None).unwrap();
        for op in &auto.ops {
            apply(&mut font, op).unwrap();
        }
        let av = configuration(&font, "A", "V").unwrap().unwrap();
        let ta = configuration(&font, "T", "a").unwrap();
        assert_ne!(
            Some(&av),
            ta.as_ref(),
            "a diagonal pair and a flat-topped one differ"
        );
        assert_eq!(configuration(&font, "zz", "A").unwrap(), None);

        let suggestions = propagate_hand_pair(&font, "A", "V", -250.0).unwrap();
        assert!(!suggestions.is_empty());
        assert!(suggestions.len() <= SUGGESTIONS_MOST);
        assert!(
            suggestions
                .iter()
                .all(|s| !(s.left == "A" && s.right == "V")),
            "the pair itself is not proposed"
        );
        assert!(
            suggestions
                .iter()
                .all(|s| (s.suggested - s.now).abs() > 0.0),
            "{suggestions:?}"
        );
        // The notes are for a font whose voice is stored (or whose kerning
        // is not kept up to date with its shapes).
        let mut pinned = font.clone();
        pinned.voice = Some(Voice::default());
        let (ops, again) = hand_pair_ops(&pinned, "A", "V", -250.0, "me", 0).unwrap();
        assert_eq!(again.len(), suggestions.len());
        assert_eq!(ops.len(), 1 + suggestions.len());
        assert!(matches!(ops[0], Op::SetKern { by_hand: true, .. }));
        assert!(ops[1..].iter().all(|op| matches!(op, Op::SetNote { .. })));
        // Where kerning is kept up to date in a voice fitted from the hand
        // pairs, the pair moves the voice and its kind with it. So the
        // change holds the pair alone.
        assert!(font.auto_kerning.is_some() && font.voice.is_none());
        let (ops, none) = hand_pair_ops(&font, "A", "V", -250.0, "me", 0).unwrap();
        assert!(none.is_empty(), "{none:?}");
        assert_eq!(ops.len(), 1);

        // A pair the measure leaves alone proposes nothing.
        let quiet = propagate_hand_pair(&font, "n", "n", -5.0).unwrap();
        assert!(quiet.is_empty(), "{quiet:?}");
    }

    // An edit is kerned as a whole run kerns it, and writes only what
    // moved: the changed glyph's pairs, never a hand pair. The CLI reports
    // only the count.
    #[test]
    fn an_edit_writes_only_the_pairs_that_moved_and_leaves_hand_pairs_alone() {
        use crate::auto_kerning::{Follow, follow_ops};
        let mut font = derived_latin();
        let auto = auto_kern(&font, None, None).unwrap();
        for op in &auto.ops {
            apply(&mut font, op).unwrap();
        }
        apply(
            &mut font,
            &Op::SetKern {
                left: "T".into(),
                right: "o".into(),
                value: Some(-33.0),
                by_hand: true,
            },
        )
        .unwrap();
        // The table as a session leaves it after a hand pair: kerned again
        // in the voice that the hand pair now fits.
        let again = auto_kern(&font, None, None).unwrap();
        for op in &again.ops {
            apply(&mut font, op).unwrap();
        }
        assert!(font.auto_kerning.is_some(), "kerning follows");
        let edited = Follow::Glyphs(vec!["T".to_owned()]);
        let nothing = Op::Batch {
            label: None,
            ops: Vec::new(),
        };
        let quiet = follow_ops(&edited, &font, &font, &nothing).unwrap();
        assert!(
            quiet.is_empty(),
            "nothing changed, nothing written: {quiet:?}"
        );
        let before = font.clone();
        let edit = Op::SetSidebearings {
            glyph: "T".into(),
            left: Some(250.0),
            right: None,
        };
        apply(&mut font, &edit).unwrap();
        let moved = follow_ops(&edited, &before, &font, &edit).unwrap();
        assert!(moved.iter().any(|op| matches!(op, Op::SetKern { .. })));
        for op in &moved {
            if let Op::SetKern { left, right, .. } = op {
                assert!(
                    !(left == "T" && right == "o"),
                    "the hand pair is not re-kerned"
                );
                // T's pairs, and those of a letter built on T (Ŧ), whose ink
                // the edit moved together with T.
                let side = |s: &str| {
                    s == "T"
                        || font
                            .glyphs
                            .get(s)
                            .is_some_and(|g| g.components.iter().any(|c| c.base == "T"))
                        || representative(&font, s).as_deref() == Some("T")
                        || font
                            .groups
                            .get(s)
                            .is_some_and(|g| g.contains(&"T".to_owned()))
                };
                assert!(side(left) || side(right), "{op:?} is not T's");
            }
        }
    }

    // At every kern, the rows prepared once give exactly the same
    // distribution, bit for bit, as reading and sorting the rows at that
    // kern. This includes rows with equal seen values in row order. A kern
    // that is slightly off would pass every layer above.
    #[test]
    fn rows_prepared_once_read_at_a_kern_as_rows_read_at_that_kern_do() {
        let pen = 80.0;
        // Whites with ties, a tie across the two sides and a row apart.
        let l: Vec<f64> = vec![40.0, 10.0, 25.0, 10.0, 300.0, 25.0, 60.0, 5.0, 40.0, 10.0];
        let r: Vec<f64> = vec![20.0, 50.0, 35.0, 50.0, 15.0, 35.0, 0.0, 55.0, 20.0, 50.0];
        let rows: Vec<(usize, f64)> = (0..l.len()).map(|i| (i, 1.0 + (i % 3) as f64)).collect();
        let enclosure: Vec<f64> = (0..l.len())
            .map(|i| if i % 4 == 0 { 0.6 } else { 1.0 })
            .collect();
        let read_at = |m: &KernModel, kern: f64, enclosure: Option<&[f64]>| -> Vec<(f64, f64)> {
            let least = if m.close_weight > 0.0 {
                rows.iter()
                    .map(|(i, _)| l[*i] + r[*i])
                    .fold(f64::INFINITY, f64::min)
            } else {
                0.0
            };
            let mut seen_rows: Vec<(f64, f64)> = rows
                .iter()
                .enumerate()
                .map(|(idx, (i, weight))| {
                    let white = l[*i] + r[*i];
                    let held = white * enclosure.map_or(1.0, |e| e[idx]);
                    let weight = if m.close_weight > 0.0 {
                        weight * (-m.close_weight * ((white - least) / pen).max(0.0)).exp()
                    } else {
                        *weight
                    };
                    (seen(m, held + kern, pen), weight)
                })
                .collect();
            seen_rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            seen_rows
        };
        let without_close = KernModel {
            close_weight: 0.0,
            ..KernModel::default()
        };
        for m in [KernModel::default(), without_close] {
            for enclosure in [None, Some(enclosure.as_slice())] {
                let prepared = PairRows::new(&m, &l, &r, &rows, pen, enclosure);
                for step in -60..=30 {
                    let kern = f64::from(step) * 10.0 + 0.25;
                    assert_eq!(
                        prepared.distribution(&m, kern, pen),
                        read_at(&m, kern, enclosure),
                        "kern {kern}, enclosure {}",
                        enclosure.is_some()
                    );
                }
            }
        }
    }
}
