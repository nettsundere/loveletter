//! Marks seated on their base. To seat a mark is to place it where it
//! attaches to its base. An accented letter built from a base glyph and mark
//! glyphs (`E` and `acutecomb` for `É`) seats each mark every time the letter
//! is drawn. The base's ink shows where its top and foot are. So a base drawn
//! again, wider or taller or leaning, carries its accents with it, and a mark
//! drawn again lands where the old one did. A base that names the place
//! itself (an anchor `top` for a mark carrying `_top`) has the final say. On
//! a letter of an alphabet, the anchor sets the horizontal centre. On a
//! full-width letter, it sets the whole place, as a kana's voicing mark keeps
//! its corner of the em box.
//!
//! One mark sits beside its letter rather than over it: the apostrophe-like
//! caron of `ď`, `ľ` and `ť` (a mark carrying `_topright`). It stands to the
//! right of the stem's top, read off the ink the same way. The letter widens
//! just enough that the mark keeps half the base's right sidebearing clear.
//! A small mark high up needs less room than a stem, so the next letter
//! never lands on it, and `ľ` stays close to `l`.

use std::borrow::Cow;

use kurbo::{Affine, Point, Shape, Vec2};

use crate::error::Result;
use crate::model::{Anchor, Component, Contour, Font, Glyph};

/// How far above the base's ink a mark of the top sits, as a fraction of
/// the font's units per em.
const TOP_GAP: f64 = 0.05;
/// How far right of the base's ink a mark beside its top (`topright`)
/// starts, as a fraction of the font's units per em.
const SIDE_GAP: f64 = 0.03;
/// The white between a letter's ink and a mark beside its top. It is a
/// fraction of the em, and never under 40% of the pen width, so it never
/// looks like a crack in the letter (the review reports white under 35% of
/// the pen width as one). The letter stays as narrow as that allows.
fn side_gap(font: &Font, base: &Glyph) -> f64 {
    (SIDE_GAP * f64::from(font.metrics.upm)).max(0.4 * font.pen_of(base).width)
}

/// How far above a mark's ink the next mark of its group stacks (below it
/// for a mark under the letter), as a fraction of the em.
///
/// The two marks must be told apart at text sizes, and that is a matter of
/// pixels, not of the pen: at 24 pixels to the em a text recogniser lost
/// the hook of `ẳ` with 27 and with 37 units of white under it, and saw it
/// with 52, in a regular and in a bold weight alike. The gap was 0.03 em
/// until 2026-11-14, to keep `Ế` clear of the line above; that left 27
/// units, a third of the pen, which the review itself calls a crack. With
/// 0.055 em the white is 52 units under a mark that dips 3 below its
/// origin. A font that wants another place gives the lower mark an anchor
/// of the group's name (`top` on a breve).
const STACK_GAP: f64 = 0.055;
/// How far down from a letter's top its horn starts (`ơ`, `ư`), as a
/// fraction of the letter's height.
const HORN_DROP: f64 = 0.2;

/// The band of ink, as a fraction of the pen width, that shows where a
/// letter's top (or its foot) is centred. The review uses the same band to
/// measure a mark off centre.
const BAND: f64 = 0.15;

/// The components of `glyph` with every mark seated on the base. The base is
/// the first component that is not a mark. A glyph with no base, or no mark,
/// comes back as it is.
pub fn seated_components(font: &Font, glyph: &Glyph) -> Result<Vec<Component>> {
    let mut components = glyph.components.clone();
    let is_mark = |c: &Component| font.glyphs.get(&c.base).is_some_and(Glyph::is_mark);
    let Some(base) = components.iter().find(|c| !is_mark(c)).cloned() else {
        return Ok(components);
    };
    let Some(base_glyph) = font.glyphs.get(&base.base) else {
        return Ok(components);
    };
    // The mark seated last in each group. The next mark of the group stacks
    // on it (the acute of `ế` on its circumflex), as `mkmk` stacks a typed
    // accent on the one before it.
    let mut last: Vec<(String, Component)> = Vec::new();
    for c in components.iter_mut().filter(|c| is_mark(c)) {
        let Some(mark) = font.glyphs.get(&c.base) else {
            continue;
        };
        // A mark that sits both above and below (one drawing carrying both a
        // `_top` and a `_bottom` anchor) takes whichever place its base
        // offers. The below-form is the above-form translated, never a
        // second drawing mirrored from the first.
        let mut placed: Option<(&str, &Anchor, Point, bool)> = None;
        for (group, anchor) in mark.mark_anchors() {
            let under = last
                .iter()
                .find(|(g, _)| g == group)
                .and_then(|(_, u)| Some((u.affine(), font.glyphs.get(&u.base)?)));
            let place = match under {
                Some((at, under)) => match stack_point(font, under, group)? {
                    Some(p) => at * p,
                    None => continue,
                },
                None => match attach_point(font, base_glyph, group)? {
                    Some(p) => base.affine() * p,
                    None => continue,
                },
            };
            placed = Some((group, anchor, place, under.is_some()));
            break;
        }
        let Some((group, anchor, place, stacked)) = placed else {
            continue;
        };
        // The mark is drawn leaning with the font, so its anchor leans too.
        let own = font.metrics.slant() * Point::new(anchor.x, anchor.y);
        let linear = Affine::new([
            c.transform[0],
            c.transform[1],
            c.transform[2],
            c.transform[3],
            0.0,
            0.0,
        ]);
        let moved = linear * own;
        c.transform[4] = place.x - moved.x;
        c.transform[5] = place.y - moved.y;
        // A mark beside the top, placed from the ink, starts where its own
        // ink starts, not where its anchor is. A round end or a lean reaches
        // left of the anchor, back toward the stem, and would narrow the gap
        // into a crack.
        if group == "topright"
            && base_glyph.base_anchor(group).is_none()
            && let Some(left) = ink(font, mark)?
                .iter()
                .filter_map(|contour| contour.path.to_bezpath().ok())
                .map(|path| (c.affine() * path).bounding_box().x0)
                .reduce(f64::min)
        {
            c.transform[4] += place.x - left;
        }
        // A mark drawn apart from its letter (a dieresis, a dot below)
        // keeps enough white between them that it never looks like a crack,
        // however heavy the pen that draws both.
        if !stacked && let Some(away) = clear_of_base(font, base_glyph, &base, mark, c, group)? {
            let along =
                font.metrics.slant() * Point::new(0.0, away) - font.metrics.slant() * Point::ZERO;
            c.transform[4] += along.x;
            c.transform[5] += along.y;
        }
        // In whole units, as a built font places a part. The letter drawn
        // here then matches the built one to the unit, and a mark stacked on
        // it starts from where the built font has it.
        c.transform[4] = c.transform[4].round();
        c.transform[5] = c.transform[5].round();
        last.retain(|(g, _)| g != group);
        last.push((group.to_owned(), c.clone()));
    }
    centre_middle_dot(font, glyph, &mut components)?;
    seat_marks_by_ink(font, glyph, &mut components)?;
    Ok(components)
}

/// Seat the marks placed on an Arabic letter (a hamza, a madda) by ink. Each
/// mark stands the same white, [`TOP_GAP`] of the em, over the letter's ink
/// in its own column. A mark of the foot stands under it instead, such as
/// the hamza of `إ`, which hangs below the alef instead of on it. This holds
/// however the mark's drawing sits on its anchor, and whichever part of a
/// ligature it stands over: the madda of `آ` and of `لآ` alike. (The letters'
/// dots keep one gap over the letter's top: see the template.) A mark that
/// sits both over and under is placed as already seated.
fn seat_marks_by_ink(font: &Font, glyph: &Glyph, components: &mut [Component]) -> Result<()> {
    if components.len() < 2 || font.script_of_glyph(glyph) != Some("arabic") {
        return Ok(());
    }
    let Some(base) = components.first().cloned() else {
        return Ok(());
    };
    let Some(base_glyph) = font.glyphs.get(&base.base) else {
        return Ok(());
    };
    let base_at = base.affine();
    let under: Vec<Point> = ink_points(font, base_glyph)?
        .into_iter()
        .map(|p| base_at * p)
        .collect();
    let gap = TOP_GAP * f64::from(font.metrics.upm);
    for c in components.iter_mut().skip(1) {
        let Some(part) = font.glyphs.get(&c.base) else {
            continue;
        };
        if !part.is_mark() {
            continue;
        }
        let at = c.affine();
        let Some(drawn) = ink(font, part)?
            .iter()
            .filter_map(|contour| contour.path.to_bezpath().ok())
            .map(|p| (at * p).bounding_box())
            .reduce(|a, b| a.union(b))
        else {
            continue;
        };
        // Over the letter or under it, as the mark's own anchor names.
        let groups: Vec<&str> = part.mark_anchors().map(|(g, _)| g).collect();
        let over = match groups[..] {
            ["top"] => true,
            ["bottom"] => false,
            _ => continue,
        };
        let column = under
            .iter()
            .filter(|p| p.x >= drawn.x0 && p.x <= drawn.x1)
            .map(|p| p.y);
        let dy = if over {
            let Some(top) = column.reduce(f64::max) else {
                continue;
            };
            top.max(rims(&under, drawn).unwrap_or(f64::MIN)) + gap - drawn.y0
        } else {
            let Some(foot) = column.reduce(f64::min) else {
                continue;
            };
            foot - gap - drawn.y1
        };
        c.transform[5] = (c.transform[5] + dy).round();
    }
    Ok(())
}

/// How high the rims of a cup stand around a mark over it, or `None` when the
/// mark does not stand over a cup. The ink under the mark is the floor of a
/// cup when the letter's ink rises higher on both sides of the mark. A mark
/// seated over that floor would sit in the cup (the hamza of final ئ in the
/// bowl of its yeh), so it stands over the lower rim instead. A mark over the
/// top of its letter (the alef of أ, the head of ؤ) has no higher ink on
/// both sides and keeps its place.
fn rims(under: &[Point], drawn: kurbo::Rect) -> Option<f64> {
    let highest = |keep: &dyn Fn(f64) -> bool| {
        under
            .iter()
            .filter(|p| keep(p.x))
            .map(|p| p.y)
            .reduce(f64::max)
    };
    let floor = highest(&|x| x >= drawn.x0 && x <= drawn.x1)?;
    let left = highest(&|x| x < drawn.x0)?;
    let right = highest(&|x| x > drawn.x1)?;
    let rim = left.min(right);
    (rim > floor).then_some(rim)
}

/// The least white between a letter and a mark drawn apart from it, as a
/// fraction of the letter's pen width. This is the white that the letters
/// accepted by the owner keep between two parts (see the review's crowding
/// line, 35%).
const MARK_CLEAR: f64 = 0.5;

/// How far up (down, for a mark under the letter) `mark`, placed by `c` on
/// `base` (placed by `placed`), must move so that the white between their
/// inks is at least [`MARK_CLEAR`] of the pen width. This applies only to a
/// mark drawn apart from its letter, with all of its drawing past its own
/// anchor (a dieresis over it, a dot under it). So a cedilla or an ogonek,
/// drawn to hang from the letter, stays joined to it. `None` when the white
/// is already enough.
fn clear_of_base(
    font: &Font,
    base: &Glyph,
    placed: &Component,
    mark: &Glyph,
    c: &Component,
    group: &str,
) -> Result<Option<f64>> {
    let above = match group {
        "top" => true,
        "bottom" => false,
        _ => return Ok(None),
    };
    let Some((_, anchor)) = mark.mark_anchors().find(|(g, _)| *g == group) else {
        return Ok(None);
    };
    let own: Vec<kurbo::BezPath> = ink(font, mark)?
        .iter()
        .filter_map(|contour| contour.path.to_bezpath().ok())
        .collect();
    let Some(own_box) = own
        .iter()
        .map(Shape::bounding_box)
        .reduce(|a, b| a.union(b))
    else {
        return Ok(None);
    };
    // Whether the mark is drawn apart comes from its skeleton. So a heavier
    // pen whose ink reaches past the anchor does not make a dot below part
    // of its letter.
    let drawn_box = mark
        .strokes
        .iter()
        .filter_map(|s| s.skeleton.to_bezpath().ok())
        .map(|p| p.bounding_box())
        .reduce(|a, b| a.union(b))
        .unwrap_or(own_box);
    let apart = if above {
        drawn_box.y0 > anchor.y
    } else {
        drawn_box.y1 < anchor.y
    };
    if !apart {
        return Ok(None);
    }
    let at = c.affine();
    let Some(drawn) = own
        .iter()
        .map(|p| (at * p.clone()).bounding_box())
        .reduce(|a, b| a.union(b))
    else {
        return Ok(None);
    };
    let base_at = placed.affine();
    let under: Vec<f64> = ink_points(font, base)?
        .into_iter()
        .map(|p| base_at * p)
        .filter(|p| p.x >= drawn.x0 && p.x <= drawn.x1)
        .map(|p| p.y)
        .collect();
    let edge = if above {
        under.iter().copied().reduce(f64::max)
    } else {
        under.iter().copied().reduce(f64::min)
    };
    let Some(edge) = edge else {
        return Ok(None);
    };
    let white = if above {
        drawn.y0 - edge
    } else {
        edge - drawn.y1
    };
    let least = MARK_CLEAR * font.pen_of(base).width;
    Ok((white < least).then(|| {
        let by = least - white;
        if above { by } else { -by }
    }))
}

/// The middle dot (`·`) is the period lifted to the middle of the
/// x-height. Where the period's dot sits depends on its pen and on the
/// overshoot that carries it under the baseline (see `round_dots`). So a
/// fixed lift lands it low in one style and high in a heavier one. This
/// function reads the period's ink instead, stood upright, and puts its
/// centre at the middle of the x-height. The placement is one on the
/// upright letter (see [`crate::parts::placed_as_drawn`]): the drawing
/// leans it with the font, so in an italic the dot stands where its period
/// would stand once set upright. It applies only to a middle dot drawn as
/// one component. A middle dot with strokes of its own is placed as drawn.
fn centre_middle_dot(font: &Font, glyph: &Glyph, components: &mut [Component]) -> Result<()> {
    if !is_middle_dot(glyph) {
        return Ok(());
    }
    let [c] = components else {
        return Ok(());
    };
    let Some(base) = font.glyphs.get(&c.base).filter(|b| !b.is_mark()) else {
        return Ok(());
    };
    let linear = Affine::new([
        c.transform[0],
        c.transform[1],
        c.transform[2],
        c.transform[3],
        0.0,
        0.0,
    ]);
    let Some(ink) = ink(font, base)?
        .iter()
        .filter_map(|contour| contour.path.to_bezpath().ok())
        .map(|path| (linear * path).bounding_box())
        .reduce(|a, b| a.union(b))
    else {
        return Ok(());
    };
    let centre = font.metrics.slant().inverse() * ink.center();
    let target = Point::new(centre.x, font.metrics.x_height / 2.0);
    // In whole units, as a built font places a part.
    c.transform[4] = (target.x - centre.x).round();
    c.transform[5] = (target.y - centre.y).round();
    Ok(())
}

/// Whether `glyph` is a middle dot drawn as one component (the period),
/// which [`seated_components`] centres on the middle of the x-height.
fn is_middle_dot(glyph: &Glyph) -> bool {
    glyph.unicodes.contains(&'\u{B7}') && glyph.strokes.is_empty() && glyph.components.len() == 1
}

/// Whether `component` of `glyph` is placed by seating rather than where its
/// transform was written. A mark sits on its base's ink, and a middle dot's
/// period on the middle of the x-height, each by the style's own ink. So the
/// style decides where it lands, not a drawing of its own.
pub fn is_seated(font: &Font, glyph: &Glyph, component: &Component) -> bool {
    font.glyphs.get(&component.base).is_some_and(Glyph::is_mark)
        || (is_middle_dot(glyph) && font.glyphs.contains_key(&component.base))
}

/// The advance of an accented letter: its base's, as long as the base sits
/// where it was drawn. It is widened by however far a mark beside the base
/// (`topright`) or on its shoulder (`horn`) reaches past the base's ink and
/// half its right sidebearing. A middle dot drawn as the period has the
/// period's width. `None` for a glyph built from no mark.
pub fn seated_advance(font: &Font, glyph: &Glyph) -> Option<f64> {
    let is_mark = |c: &Component| font.glyphs.get(&c.base).is_some_and(Glyph::is_mark);
    // A middle dot is the period lifted (see `centre_middle_dot`). Seated
    // over the period's own place, it is as wide as the period too, so its
    // sidebearings are the period's. If it were spaced on its own, the
    // spacing would move the dot sideways, and the next seating would put it
    // back.
    if is_middle_dot(glyph)
        && let Some(period) = glyph
            .components
            .first()
            .and_then(|c| font.glyphs.get(&c.base))
        && !period.is_mark()
    {
        return Some(period.advance);
    }
    if crate::parts::linked_to(font, glyph).is_some() {
        // A look-alike linked whole (Cyrillic `о` to Latin `o`) is as wide
        // as its source too, for the same reason.
    } else if !glyph.components.iter().any(is_mark) || !glyph.strokes.is_empty() {
        return None;
    }
    let base = glyph.components.iter().find(|c| !is_mark(c))?;
    let unmoved = base.transform == [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let base_glyph = font.glyphs.get(&base.base).filter(|_| unmoved)?;
    Some(base_glyph.advance + side_overhang(font, glyph, base_glyph))
}

/// How far the marks beside a letter's top reach past its base's ink and
/// half its right sidebearing, in font units. 0 when the letter carries
/// none, or when they stay within that. The other half of the sidebearing is
/// the mark's own room before the next letter.
fn side_overhang(font: &Font, glyph: &Glyph, base: &Glyph) -> f64 {
    let right_of = |outline: &[Contour], at: Affine| -> Option<f64> {
        outline
            .iter()
            .filter_map(|c| c.path.to_bezpath().ok())
            .map(|p| (at * p).bounding_box().x1)
            .reduce(f64::max)
    };
    // Use the drawing as it is now, even when an undo has just put a glyph
    // back with its outline left to be drawn from its strokes. Otherwise the
    // same letter would come out narrower after an undo than before it.
    let drawn = |g| ink(font, g).unwrap_or_else(|_| Cow::Borrowed(&g.outline));
    let Some(ink_right) = right_of(&drawn(base), Affine::IDENTITY) else {
        return 0.0;
    };
    let edge = ink_right + (base.advance - ink_right).max(0.0) / 2.0;
    glyph
        .components
        .iter()
        .filter_map(|c| {
            let mark = font.glyphs.get(&c.base)?;
            let (group, _) = mark.mark_anchors().next()?;
            matches!(group, "topright" | "horn").then(|| right_of(&drawn(mark), c.affine()))?
        })
        // Whole units, as every advance the font is drawn with.
        .map(|right| (right - edge).round())
        .fold(0.0, f64::max)
}

/// The ink of `glyph` as it is drawn now. A glyph whose outline is not drawn
/// yet (one just put back by an undo, with its outline left to be drawn from
/// its strokes) is drawn here. So a mark never sits on a drawing that is
/// gone, and a letter is never spaced by one.
fn ink<'a>(font: &Font, glyph: &'a Glyph) -> Result<Cow<'a, [Contour]>> {
    if glyph.outline.is_empty() && crate::ops::outline_is_derived(glyph) {
        let drawn = crate::expand::expand_named(
            font,
            &glyph.name,
            &crate::expand::ExpandOptions::default(),
        )?;
        return Ok(Cow::Owned(drawn));
    }
    Ok(Cow::Borrowed(&glyph.outline))
}

/// Where a mark of `group` attaches to `base`, in the base's own units. It is
/// the base's anchor of that name when it has one. Otherwise it is read off
/// the base's ink:
/// - `top`: the middle of its top, a gap above it;
/// - `bottom`: its foot on the baseline;
/// - `ogonek`: its right foot;
/// - `topright`: just right of the ink at its top, level with that top.
///
/// `None` for a base with no ink.
fn attach_point(font: &Font, base: &Glyph, group: &str) -> Result<Option<Point>> {
    // A full-width letter (a kana) stands in the em box, and its voicing
    // mark sits where the letter's designer put it in that box, by the
    // upper right corner. Placed from the ink, the mark would climb out of
    // the em over a tall kana (ヂ, ド) and drop into the middle of a low
    // one (べ).
    if group == "top"
        && base
            .unicodes
            .iter()
            .any(|c| crate::line_setting::full_width_char(*c))
        && let Some(a) = base.base_anchor(group)
    {
        return Ok(Some(Point::new(a.x, a.y)));
    }
    // A horn starts where the letter names the place: an anchor `horn` on
    // the upright drawing, which leans with it. A joined hand's o runs its
    // exit stroke along its top. Placed from the ink, the horn of `ơ` would
    // grow out of the far end of the join.
    if group == "horn"
        && let Some(a) = base.base_anchor(group)
    {
        return Ok(Some(font.metrics.slant() * Point::new(a.x, a.y)));
    }
    // A mark of the top follows its base's own ink height. The stored anchor
    // keeps the horizontal centre that the letter's designer chose, but the
    // height is read off the ink. So an x-height letter carries the mark at
    // its own top, and an ascender at its own. One fixed top would float
    // above the short letter and sit low on the tall one. A base with no ink
    // keeps its stored anchor as it was drawn.
    if let Some(p) = place_on(font, base, &ink_points(font, base)?, group) {
        return Ok(Some(match base.base_anchor(group) {
            Some(a) if group == "top" => Point::new(a.x, p.y),
            _ => p,
        }));
    }
    Ok(base.base_anchor(group).map(|a| Point::new(a.x, a.y)))
}

/// The translation that takes a mark's above-form to its below-form, in the
/// mark's own units. A mark that sits both over and under its base is one
/// drawing, with a `_top` anchor for above and a `_bottom` anchor for below.
/// So its below-form is its above-form moved by this vector. It is never a
/// second drawing mirrored from the first, because that is how the two
/// drift apart. `None` for a mark that does not carry both anchors.
pub fn below_form_translation(mark: &Glyph) -> Option<Vec2> {
    let at = |group: &str| {
        mark.mark_anchors()
            .find(|(g, _)| *g == group)
            .map(|(_, a)| Point::new(a.x, a.y))
    };
    Some(at("bottom")? - at("top")?)
}

/// The ink of `glyph` as points: its outline as drawn, curves followed
/// closely.
fn ink_points(font: &Font, glyph: &Glyph) -> Result<Vec<Point>> {
    // The ink as drawn, with curves followed closely, because a bowl's top
    // lies between the points that a path is written with. The function takes
    // points every couple of units along it. So a curve stored as a few long
    // cubics measures as wide at its top as the same curve stored as many
    // short lines.
    let outline = ink(font, glyph)?;
    let mut points: Vec<Point> = Vec::new();
    // Where the subpath started. Closing it draws a line back there, which
    // is ink like any other. The same contour read back from a file can start
    // at another point, and then its closing line can be a leg of the letter.
    let mut start: Option<Point> = None;
    let line_to = |points: &mut Vec<Point>, p: Point| {
        if let Some(&from) = points.last() {
            let n = ((p - from).hypot() / 2.0).ceil() as usize;
            for k in 1..n {
                points.push(from.lerp(p, k as f64 / n as f64));
            }
        }
        points.push(p);
    };
    for contour in outline.iter() {
        let path = contour.path.to_bezpath()?;
        kurbo::flatten(path.elements().iter().copied(), 0.25, |el| match el {
            kurbo::PathEl::MoveTo(p) => {
                start = Some(p);
                points.push(p);
            }
            kurbo::PathEl::LineTo(p) => line_to(&mut points, p),
            kurbo::PathEl::ClosePath => {
                if let Some(p) = start {
                    line_to(&mut points, p);
                }
            }
            _ => {}
        });
    }
    Ok(points)
}

/// Where a mark of `group` attaches to `base`, read off its ink `points`
/// (see [`attach_point`]).
fn place_on(font: &Font, base: &Glyph, points: &[Point], group: &str) -> Option<Point> {
    if points.is_empty() {
        return None;
    }
    let top = points.iter().map(|p| p.y).fold(f64::MIN, f64::max);
    let bottom = points.iter().map(|p| p.y).fold(f64::MAX, f64::min);
    // The letter's top edge, as the review measures it: the ink within a
    // fraction of the pen width of the very top. Its foot likewise.
    let band = font.pen_of(base).width * BAND;
    let centre = |near: &dyn Fn(&Point) -> bool| -> Option<f64> {
        let xs: Vec<f64> = points.iter().filter(|p| near(p)).map(|p| p.x).collect();
        let lo = xs.iter().copied().fold(f64::MAX, f64::min);
        let hi = xs.iter().copied().fold(f64::MIN, f64::max);
        (!xs.is_empty()).then_some((lo + hi) / 2.0)
    };
    let upm = f64::from(font.metrics.upm);
    // A mark of the foot (cedilla, ogonek) hangs from the base's ink and
    // starts half a pen width inside it. So the two are one shape, not two
    // shapes split by a crack.
    let foot = bottom + 0.5 * font.pen_of(base).width;
    let capital = base.unicodes.iter().any(|c| c.is_uppercase());
    let slant = font.metrics.slant();
    let top_centre = || -> Option<f64> {
        let at_top: Vec<Point> = points
            .iter()
            .copied()
            .filter(|p| p.y >= top - band)
            .collect();
        top_middle(&at_top, points, top, bottom, capital, slant)
    };
    // A gap read off the ink is measured along the letter's own upright,
    // which leans in an italic. A mark lifted straight up off a leaning top
    // lands behind it, left of where a reader sees the letter's middle.
    let along =
        |from: Point, rise: f64| from + (slant * Point::new(0.0, rise) - slant * Point::ZERO);
    match group {
        "top" => top_centre().map(|x| along(Point::new(x, top), TOP_GAP * upm)),
        "bottom" => {
            centre(&|p| p.y <= bottom + band).map(|x| along(Point::new(x, bottom), foot - bottom))
        }
        "ogonek" => points
            .iter()
            .filter(|p| p.y <= bottom + band)
            .map(|p| p.x)
            .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))))
            .map(|x| along(Point::new(x - 0.03 * upm, bottom), foot - bottom)),
        // Half a pen width deeper than the band. A round end narrows the
        // stem's top into its cap, and the mark beside it stands by the
        // stem's side, not by the cap.
        "topright" => points
            .iter()
            .filter(|p| p.y >= top - band - 0.5 * font.pen_of(base).width)
            .map(|p| p.x)
            .reduce(f64::max)
            .map(|x| Point::new(x + side_gap(font, base), top)),
        // The horn of `ơ` and `ư` grows out of the letter's right shoulder:
        // the middle of the outermost wall, a fifth of the way down from
        // the top. So it leaves a bowl where the bowl turns, and a stem
        // near its top.
        "horn" => {
            let level = top - HORN_DROP * (top - bottom);
            points
                .iter()
                .filter(|p| p.y >= level)
                .map(|p| p.x)
                .reduce(f64::max)
                .map(|x| Point::new(x - 0.5 * font.pen_of(base).width, level))
        }
        _ => None,
    }
}

/// Where the next mark of `group` stacks on `mark` (the acute of `ế` on its
/// circumflex). It is the mark's own anchor of that name when it has one.
/// Otherwise it is on the axis that the mark is centred on, a gap past its
/// ink: above it for a mark over the letter, below it for one under. `None`
/// for a mark of any other group, or with no ink; the next mark then sits on
/// the letter.
fn stack_point(font: &Font, mark: &Glyph, group: &str) -> Result<Option<Point>> {
    if let Some(a) = mark.base_anchor(group) {
        return Ok(Some(Point::new(a.x, a.y)));
    }
    let Some((_, own)) = mark.mark_anchors().find(|(g, _)| *g == group) else {
        return Ok(None);
    };
    let points = ink_points(font, mark)?;
    let gap = STACK_GAP * f64::from(font.metrics.upm);
    let y = match group {
        "top" => points.iter().map(|p| p.y).reduce(f64::max).map(|y| y + gap),
        "bottom" => points.iter().map(|p| p.y).reduce(f64::min).map(|y| y - gap),
        _ => None,
    };
    // The axis leans with the font, as the mark is drawn.
    Ok(y.map(|y| font.metrics.slant() * Point::new(own.x, y)))
}

/// The prefix of the identifier of an anchor read off the ink, in the source
/// files (`loveletter.ink.top`). Reading the files back leaves such anchors
/// out, so the letter keeps following its ink, and only the built font holds
/// the anchor.
pub const DERIVED_ANCHOR: &str = "loveletter.ink";

/// Whether `glyph` is a combining accent: a mark at a code point of the
/// combining diacritical blocks, typed after the letter that it goes on.
pub fn is_accent(glyph: &Glyph) -> bool {
    glyph.is_mark() && glyph.unicodes.iter().any(|&c| {
        matches!(
            u32::from(c),
            0x300..=0x36F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F
        )
    })
}

/// Whether `glyph` is a letter that combining accents are typed over: a
/// letter of Latin, Greek or Cyrillic, the scripts that those accents serve.
///
/// A form of such a letter takes them as the letter does: a joined form
/// (`a.join_alone`), a variant (`a.v2`), an alternate (`a.sc`). The form
/// carries no code point of its own, and it is the form that text sets. In
/// a joined font an accent typed after a letter used to stand beside it.
pub fn takes_accents(font: &Font, glyph: &Glyph) -> bool {
    if glyph.is_mark() {
        return false;
    }
    let is_letter = |glyph: &Glyph| {
        glyph.unicodes.iter().any(|&c| {
            c.is_alphabetic()
                && matches!(
                    crate::score::script_of_char(c),
                    Some("latin" | "greek" | "cyrillic")
                )
        })
    };
    is_letter(glyph)
        || glyph
            .name
            .split_once('.')
            .filter(|(letter, _)| !letter.is_empty())
            .and_then(|(letter, _)| font.glyphs.get(letter))
            .is_some_and(|letter| !letter.is_mark() && is_letter(letter))
}

/// The groups that the combining accents of `font` attach to (`top`,
/// `bottom`, `horn`…), in the order that the font first names them.
pub fn accent_groups(font: &Font) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    for glyph in font.ordered_glyphs().filter(|g| is_accent(g)) {
        for (group, _) in glyph.mark_anchors() {
            if !groups.iter().any(|g| g == group) {
                groups.push(group.to_owned());
            }
        }
    }
    groups
}

/// Where `glyph` takes `mark` when the mark is typed after it rather than
/// drawn into one accented letter. It is the anchor that the glyph names for
/// the mark's group. Otherwise, for a combining accent, it is the place where
/// this module seats it (on a letter's ink, or stacked on the accent before
/// it). The built font carries the same places (see [`derived_anchors`]), so
/// `layout` and a text engine set `q̂́` alike. `None` where the mark does not
/// attach.
pub fn offered_place(font: &Font, glyph: &Glyph, mark: &Glyph) -> Result<Option<(Point, Point)>> {
    for (group, own) in mark.mark_anchors() {
        let own = Point::new(own.x, own.y);
        if let Some(a) = glyph.base_anchor(group) {
            return Ok(Some((Point::new(a.x, a.y), own)));
        }
        if !is_accent(mark) {
            continue;
        }
        let place = if glyph.is_mark() {
            if !is_accent(glyph) {
                continue;
            }
            stack_point(font, glyph, group)?
        } else if takes_accents(font, glyph) {
            place_on(font, glyph, &ink_points(font, glyph)?, group)
        } else {
            None
        };
        if let Some(place) = place {
            // In whole units, as the built font's anchor is.
            return Ok(Some((Point::new(place.x.round(), place.y.round()), own)));
        }
    }
    Ok(None)
}

/// The anchors that the built font gives `glyph` beyond its own, read off its
/// ink as [`offered_place`] reads them. A letter that combining accents are
/// typed over offers each of `groups` (from [`accent_groups`]). A combining
/// accent offers the next accent of its own group a place to stack on. So the
/// compiler writes `mark` and `mkmk` for them. A place that the glyph names
/// itself is left to it. Empty for any other glyph.
pub fn derived_anchors(font: &Font, glyph: &Glyph, groups: &[String]) -> Result<Vec<Anchor>> {
    let unnamed = |g: &&String| glyph.base_anchor(g).is_none();
    // In whole units, as the file keeps them, and never a negative zero: a
    // foot read a hair below the baseline is at 0, not at -0.
    let whole = |v: f64| crate::stored_outline::without_negative_zero(v.round());
    let mut out = Vec::new();
    if is_accent(glyph) {
        for group in groups.iter().filter(unnamed) {
            if glyph.mark_anchors().any(|(g, _)| g == group)
                && let Some(p) = stack_point(font, glyph, group)?
            {
                out.push(Anchor {
                    name: group.clone(),
                    x: whole(p.x),
                    y: whole(p.y),
                });
            }
        }
    } else if takes_accents(font, glyph) && groups.iter().any(|g| unnamed(&g)) {
        let points = ink_points(font, glyph)?;
        for group in groups.iter().filter(unnamed) {
            if let Some(p) = place_on(font, glyph, &points, group) {
                out.push(Anchor {
                    name: group.clone(),
                    x: whole(p.x),
                    y: whole(p.y),
                });
            }
        }
    }
    Ok(out)
}

/// The middle of a letter's top, where a mark over it is centred. It is the
/// middle of the ink at its very top (`at_top`). For a capital whose top is
/// a flourish, it is the middle of its upper half instead. A script hand
/// starts E, U or И with a curl that rises above the arm at the stem's
/// top-left. So the ink at the very top is a narrow knot over the stem, under
/// half as wide as the letter's upper half, and a mark centred on it would
/// sit over the stem. The upper half is measured upright, so a leaning
/// letter's middle is the one that a reader sees. `None` with no ink at the
/// top.
pub(crate) fn top_middle(
    at_top: &[Point],
    ink: &[Point],
    top: f64,
    bottom: f64,
    capital: bool,
    slant: Affine,
) -> Option<f64> {
    let span = |xs: &mut dyn Iterator<Item = f64>| {
        xs.fold(None, |m: Option<(f64, f64)>, x| {
            Some(m.map_or((x, x), |(lo, hi)| (lo.min(x), hi.max(x))))
        })
    };
    // Measured upright, as a reader sees a leaning letter. The ends of the
    // top stand at different heights, and leaning moves each by its own
    // amount.
    let upright = slant.inverse();
    let lean_back = |x: f64| (slant * Point::new(x, top)).x;
    let (ulo, uhi) = span(&mut at_top.iter().map(|p| (upright * *p).x))?;
    let (lo, hi) = (lean_back(ulo), lean_back(uhi));
    if !capital {
        return Some((lo + hi) / 2.0);
    }
    let middle = (top + bottom) / 2.0;
    let Some((ulo, uhi)) = span(
        &mut ink
            .iter()
            .filter(|p| p.y >= middle)
            .map(|p| (upright * *p).x),
    ) else {
        return Some((lo + hi) / 2.0);
    };
    if hi - lo >= (uhi - ulo) * 0.5 {
        return Some((lo + hi) / 2.0);
    }
    Some((slant * Point::new((ulo + uhi) / 2.0, top)).x)
}

/// A mark drawn into a baked glyph's outline: the dots of a baked `ё`, the
/// dot of a baked `i` or `!`, the upper dot of `:`. A baked glyph is its
/// base and its marks in one drawing, so nothing places the mark. This type
/// reads the mark back off the shapes, as an anchor where the mark sits.
/// Moving the anchor then moves the mark (see [`set_baked_anchors`]), as
/// moving a base's anchor moves the mark seated on it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct BakedMark {
    /// Where the mark sits, named for its place: `top` for a mark over the
    /// base (at the middle of the mark's foot), `bottom` for one under it
    /// (at the middle of its top). Read off the outline every time, never
    /// stored: `glyph set-anchors` with this anchor somewhere else moves
    /// the mark there.
    pub anchor: Anchor,
    /// The outline contours the mark is drawn with, by their index in the
    /// glyph's outline.
    pub contours: Vec<usize>,
}

/// The marks drawn into `glyph`'s outline when it is baked: the pieces of
/// ink that stand apart over or under its base. The base is the piece with
/// the most ink (the lowest of pieces about as large, so the dot on the line
/// is the colon's base). Pieces whose boxes meet count as one piece, so a
/// counter belongs to its bowl and a bar to the bowl that it crosses. All
/// pieces over the base form one `top` mark, and all pieces under it one
/// `bottom` mark. When the glyph names that anchor itself, the anchor keeps
/// its own meaning. Empty for a glyph that is not baked, or has no piece
/// apart.
pub fn baked_marks(glyph: &Glyph) -> Vec<BakedMark> {
    if !glyph.baked {
        return Vec::new();
    }
    let boxes: Vec<Option<kurbo::Rect>> = glyph
        .outline
        .iter()
        .map(|c| c.path.to_bezpath().ok().map(|p| p.bounding_box()))
        .collect();
    // Pieces: contours whose boxes meet, gathered until no more meet.
    let mut pieces: Vec<(kurbo::Rect, Vec<usize>)> = Vec::new();
    for (i, b) in boxes.iter().enumerate() {
        let Some(mut b) = *b else {
            continue;
        };
        let mut members = vec![i];
        while let Some(at) = pieces.iter().position(|(r, _)| meets(*r, b)) {
            let (r, m) = pieces.swap_remove(at);
            b = b.union(r);
            members.extend(m);
        }
        members.sort_unstable();
        pieces.push((b, members));
    }
    if pieces.len() < 2 {
        return Vec::new();
    }
    let size = |r: &kurbo::Rect| r.width().max(1.0) * r.height().max(1.0);
    let largest = pieces.iter().map(|(r, _)| size(r)).fold(0.0, f64::max);
    let Some(base) = pieces
        .iter()
        .filter(|(r, _)| size(r) >= 0.9 * largest)
        .map(|(r, _)| *r)
        .min_by(|a, b| a.y0.total_cmp(&b.y0))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (group, apart) in [
        (
            "top",
            &(|r: &kurbo::Rect| r.y0 >= base.y1) as &dyn Fn(&kurbo::Rect) -> bool,
        ),
        ("bottom", &|r: &kurbo::Rect| r.y1 <= base.y0),
    ] {
        if glyph.base_anchor(group).is_some() {
            continue;
        }
        let mut contours: Vec<usize> = Vec::new();
        let mut ink: Option<kurbo::Rect> = None;
        for (r, members) in pieces.iter().filter(|(r, _)| apart(r)) {
            contours.extend(members);
            ink = Some(ink.map_or(*r, |i| i.union(*r)));
        }
        let Some(ink) = ink else {
            continue;
        };
        contours.sort_unstable();
        let y = if group == "top" { ink.y0 } else { ink.y1 };
        out.push(BakedMark {
            anchor: Anchor {
                name: group.to_owned(),
                x: crate::stored_outline::without_negative_zero(ink.center().x.round()),
                y: crate::stored_outline::without_negative_zero(y.round()),
            },
            contours,
        });
    }
    out
}

/// The anchors that a person edits on `glyph`: its own, then for a baked
/// glyph the anchors of the marks drawn into it (see [`baked_marks`]). So
/// the Anchors sheet shows where each mark sits, and moving an anchor there
/// moves the mark, as `glyph set-anchors` does.
pub fn anchors_to_edit(glyph: &Glyph) -> Vec<Anchor> {
    let mut out = glyph.anchors.clone();
    out.extend(baked_marks(glyph).into_iter().map(|m| m.anchor));
    out
}

/// Whether two boxes meet, edges touching included.
fn meets(a: kurbo::Rect, b: kurbo::Rect) -> bool {
    a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1
}

/// What [`set_baked_anchors`] moved: one mark of a baked glyph, by how much,
/// and the frozen strokes and shapes that draw it. Those move along, so that
/// `glyph unbake` draws the mark where it now is.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct MovedMark {
    /// The mark's anchor (`top`, `bottom`), at its new place.
    pub anchor: Anchor,
    /// How far it moved, in font units.
    pub dx: f64,
    pub dy: f64,
    /// The outline contours moved, by index.
    pub contours: Vec<usize>,
    /// The ids of the frozen strokes moved with them.
    pub strokes: Vec<String>,
    /// How many of the glyph's shapes moved with them.
    pub shapes: usize,
}

/// Set the anchors of a baked glyph, and move its marks. An anchor named as
/// one of its [`baked_marks`] and standing somewhere else moves that mark's
/// contours there. It also moves the frozen strokes and shapes drawn inside
/// the mark (upright, as strokes are kept), so unbaking draws the mark where
/// it was moved to. Those anchors are read off the shapes again and not
/// stored, and every other anchor is stored as given. Returns the glyph as
/// it was and what moved. Returns `None` for a glyph that is not baked or
/// names none of its marks; such a glyph takes its anchors as any glyph does.
pub fn set_baked_anchors(
    font: &mut Font,
    name: &str,
    anchors: &[Anchor],
) -> Result<Option<(Glyph, Vec<MovedMark>)>> {
    let glyph = font.glyph(name)?;
    let Some((g, moved)) = with_marks_moved(font.metrics.slant(), glyph, anchors)? else {
        return Ok(None);
    };
    let prev = glyph.clone();
    font.insert_glyph(g);
    Ok(Some((prev, moved)))
}

/// What [`set_baked_anchors`] would move in `glyph` given `anchors`, without
/// moving anything: empty when it would move nothing.
pub fn baked_mark_moves(font: &Font, glyph: &Glyph, anchors: &[Anchor]) -> Result<Vec<MovedMark>> {
    Ok(with_marks_moved(font.metrics.slant(), glyph, anchors)?
        .map(|(_, moved)| moved)
        .unwrap_or_default())
}

/// `glyph` with its anchors set to `anchors` and its marks moved to the
/// anchors that name them (see [`set_baked_anchors`]), and what moved.
/// `None` when it is not baked or `anchors` names none of its marks.
fn with_marks_moved(
    slant: Affine,
    glyph: &Glyph,
    anchors: &[Anchor],
) -> Result<Option<(Glyph, Vec<MovedMark>)>> {
    let marks = baked_marks(glyph);
    let ours = |a: &Anchor| marks.iter().any(|m| m.anchor.name == a.name);
    if marks.is_empty() || !anchors.iter().any(ours) {
        return Ok(None);
    }
    let mut g = glyph.clone();
    g.anchors = anchors.iter().filter(|a| !ours(a)).cloned().collect();
    let mut moved = Vec::new();
    for mark in &marks {
        let Some(to) = anchors.iter().find(|a| a.name == mark.anchor.name) else {
            continue;
        };
        let (dx, dy) = (to.x - mark.anchor.x, to.y - mark.anchor.y);
        if dx == 0.0 && dy == 0.0 {
            continue;
        }
        let by = Affine::translate((dx, dy));
        let mut ink: Option<kurbo::Rect> = None;
        for &i in &mark.contours {
            let path = g.outline[i].path.to_bezpath()?;
            let b = path.bounding_box();
            ink = Some(ink.map_or(b, |r| r.union(b)));
            g.outline[i].path = crate::model::SvgPath::from_bezpath(&(by * path));
        }
        let Some(ink) = ink else {
            continue;
        };
        // Strokes are kept upright and drawn leaning. A stroke belongs to the
        // mark when, leaning as drawn, it lies inside the mark's ink. It then
        // moves by the move stood upright.
        let inside = ink.inflate(1.0, 1.0);
        let upright = slant.inverse() * Point::new(dx, dy) - slant.inverse() * Point::ZERO;
        let mut strokes = Vec::new();
        for s in &mut g.strokes {
            let path = s.skeleton.to_bezpath()?;
            let drawn = (slant * path.clone()).bounding_box();
            if inside.contains(Point::new(drawn.x0, drawn.y0))
                && inside.contains(Point::new(drawn.x1, drawn.y1))
            {
                s.skeleton =
                    crate::model::SvgPath::from_bezpath(&(Affine::translate(upright) * path));
                strokes.push(s.id.clone());
            }
        }
        let mut shapes = 0;
        for shape in &mut g.shapes {
            let points = shape_points(shape);
            if !points.is_empty() && points.iter().all(|p| inside.contains(slant * *p)) {
                shift_shape(shape, upright.x, upright.y);
                shapes += 1;
            }
        }
        moved.push(MovedMark {
            anchor: to.clone(),
            dx,
            dy,
            contours: mark.contours.clone(),
            strokes,
            shapes,
        });
    }
    if !moved.is_empty() {
        g.status = crate::model::GlyphStatus::Designed;
    }
    Ok(Some((g, moved)))
}

/// The points that define where a shape is: its centre, or a polygon's
/// corners.
fn shape_points(shape: &crate::model::Shape) -> Vec<Point> {
    use crate::model::Shape as S;
    match shape {
        S::Circle { cx, cy, .. }
        | S::Ellipse { cx, cy, .. }
        | S::Arc { cx, cy, .. }
        | S::Drop { cx, cy, .. }
        | S::Flame { cx, cy, .. }
        | S::Rectangle { cx, cy, .. } => vec![Point::new(*cx, *cy)],
        S::Polygon { points } => points.iter().map(|p| Point::new(p[0], p[1])).collect(),
    }
}

/// Move a shape by `(dx, dy)`.
fn shift_shape(shape: &mut crate::model::Shape, dx: f64, dy: f64) {
    use crate::model::Shape as S;
    shape.shift_x(dx);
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

// Why not the CLI or the UI: moves up to the CLI: `glyph add`, `glyph set-anchors` and
// `glyph set-components` can build these small fonts, and `glyph show` shows where each
// mark sits; the CLI test covers one seating so far.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::{Anchor, Component, Contour, Font, Glyph, Metrics, SvgPath};

    fn font() -> Font {
        Font::new("Demo", "Regular", Metrics::default())
    }

    fn glyph(font: &mut Font, name: &str, anchors: Vec<Anchor>, outline: &str) {
        let mut g = Glyph::new(name, Vec::new(), 500.0);
        g.anchors = anchors;
        if !outline.is_empty() {
            g.outline = vec![Contour {
                path: SvgPath::new(outline),
            }];
        }
        font.insert_glyph(g);
    }

    fn seated(font: &Font, name: &str) -> Vec<Component> {
        seated_components(font, font.glyph(name).unwrap()).unwrap()
    }

    // A mark of the top follows the base's own ink height. The stored anchor
    // keeps the horizontal centre, and the ink sets the height. So the mark
    // neither floats over an x-height letter nor sits low on an ascender.
    #[test]
    fn a_top_mark_follows_each_bases_ink_height() {
        let mut font = font();
        let top = vec![Anchor {
            name: "top".into(),
            x: 250.0,
            y: 640.0,
        }];
        glyph(
            &mut font,
            "a",
            top.clone(),
            "M 250 0 L 250 400 L 300 400 L 300 0 Z",
        );
        glyph(&mut font, "l", top, "M 250 0 L 250 700 L 300 700 L 300 0 Z");
        glyph(
            &mut font,
            "acutecomb",
            vec![Anchor {
                name: "_top".into(),
                x: 0.0,
                y: 0.0,
            }],
            "",
        );
        for (name, base) in [("aacute", "a"), ("lacute", "l")] {
            let mut g = Glyph::new(name, Vec::new(), 500.0);
            g.components = vec![
                Component::placed(base, 0.0, 0.0, 1.0, 0.0),
                Component::placed("acutecomb", 0.0, 0.0, 1.0, 0.0),
            ];
            font.insert_glyph(g);
        }
        let a = seated(&font, "aacute");
        let l = seated(&font, "lacute");
        let mark_y = |c: &[Component]| c[1].transform[5];
        // The short letter's mark sits lower than the tall one's, although
        // both bases name the same fixed `top`.
        assert!(
            mark_y(&a) < mark_y(&l),
            "a at {}, l at {}",
            mark_y(&a),
            mark_y(&l)
        );
        assert!(mark_y(&a) < 640.0, "a's mark at {}", mark_y(&a));
        assert!(mark_y(&l) > 640.0, "l's mark at {}", mark_y(&l));
    }

    // A mark that sits both above and below is one drawing, and its
    // below-form is the above-form translated. The same glyph is seated on
    // whichever place the base offers, by a pure translation, never a mirror.
    #[test]
    fn a_mark_with_both_anchors_seats_below_where_the_base_offers_bottom() {
        let mut font = font();
        // The base offers only a bottom, and no ink to read a top off.
        glyph(
            &mut font,
            "n",
            vec![Anchor {
                name: "bottom".into(),
                x: 250.0,
                y: -200.0,
            }],
            "",
        );
        glyph(
            &mut font,
            "tehta",
            vec![
                Anchor {
                    name: "_top".into(),
                    x: 0.0,
                    y: 0.0,
                },
                Anchor {
                    name: "_bottom".into(),
                    x: 0.0,
                    y: 0.0,
                },
            ],
            "",
        );
        let mut g = Glyph::new("n_below", Vec::new(), 500.0);
        g.components = vec![
            Component::placed("n", 0.0, 0.0, 1.0, 0.0),
            Component::placed("tehta", 0.0, 0.0, 1.0, 0.0),
        ];
        font.insert_glyph(g);
        let seated = seated(&font, "n_below");
        assert_eq!(seated[1].transform[0..4], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(seated[1].transform[5], -200.0);
    }

    // The below-form of a mark is its above-form translated, not mirrored:
    // the two anchors name two placements of the one drawing.
    #[test]
    fn a_marks_below_form_is_its_above_form_translated() {
        let mut font = font();
        glyph(
            &mut font,
            "tehta",
            vec![
                Anchor {
                    name: "_top".into(),
                    x: 0.0,
                    y: 40.0,
                },
                Anchor {
                    name: "_bottom".into(),
                    x: 0.0,
                    y: -40.0,
                },
            ],
            "",
        );
        let t = below_form_translation(font.glyph("tehta").unwrap()).unwrap();
        assert_eq!((t.x, t.y), (0.0, -80.0));
    }
}
