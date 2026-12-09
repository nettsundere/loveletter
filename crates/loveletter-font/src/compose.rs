//! Ligatures composed from the font's own letters. An `f_l` is the real `f`
//! and the real `l` set side by side, with the f's hook running on into the
//! l's stem; an `f_f` shares one bar. Each letter goes in whole (every
//! stroke, shape and mark, see [`Drawing`]). The hook joins the next letter
//! only where its path covers nothing of that letter but the body that it
//! joins. So an `f_i` keeps the i's dot, and its hook stays the f's own. The
//! ligature records that it was composed (`Glyph::composed`). Every change to
//! one of its letters composes it again, so the ligatures never drift from
//! the letters that they are made of.

use kurbo::{BezPath, PathEl, Point, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Font, Glyph, GlyphStatus, Stroke, StrokeRole, SvgPath, Terminal};
use crate::ops::{Op, Reply};
use crate::parts::Drawing;
use crate::{Error, ErrorCode, Result};

/// The ligatures that a lead letter composes, as the letters that each one
/// replaces. A letter composes its doubled ligature (itself after itself:
/// `b_b`, `l_l`, `б_б`). The `f` of a text face also composes the joined
/// ligatures that it carries (fi fl ff ffi ffl ft fb fh fk fj).
pub fn ligature_sets(lead: &str) -> Vec<Vec<String>> {
    if lead != "f" {
        return vec![vec![lead.to_owned(), lead.to_owned()]];
    }
    let tails: [&[&str]; 10] = [
        &["i"],
        &["l"],
        &[lead],
        &[lead, "i"],
        &[lead, "l"],
        &["t"],
        &["b"],
        &["h"],
        &["k"],
        &["j"],
    ];
    tails
        .iter()
        .map(|tail| {
            std::iter::once(lead)
                .chain(tail.iter().copied())
                .map(str::to_owned)
                .collect()
        })
        .collect()
}

/// A ligature that could not be composed, and why, in the user's words.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Skipped {
    pub glyph: String,
    pub reason: String,
}

/// What `compose_ligatures` would do: one batch that adds or replaces every
/// ligature that it could compose, and the ones that it could not.
#[derive(Debug, Clone, PartialEq)]
pub struct Composition {
    pub op: Op,
    pub glyphs: Vec<String>,
    /// Glyphs that already existed and are replaced (undo brings them back).
    pub replaced: Vec<String>,
    pub skipped: Vec<Skipped>,
}

/// Compose the ligatures that `lead` starts (see [`ligature_sets`]) from the
/// font's current letters. A ligature whose letters the font lacks is
/// skipped with a reason. Composing none at all is an error.
pub fn compose_ligatures(font: &Font, lead: &str) -> Result<Composition> {
    // A ligature composed whole is as wide as its letters: two or three
    // cells in one glyph, which a monospace font cannot carry. A monospace
    // font's own ligatures keep one glyph per cell (`font add-code-ligatures`).
    if let Some(cell) = font.monospace {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "a monospace font sets every glyph in one cell of {cell}: a ligature of `{lead}` composed whole would span several cells in one glyph"
            ),
        )
        .with_detail("glyph", lead)
        .with_hint(
            "Compose text ligatures in a proportional font; a monospace font takes `font add-code-ligatures`, which keeps one glyph per cell.",
        ));
    }
    let lead_glyph = font.glyph(lead)?;
    // A look-alike linked to its letter (Cyrillic `а` to Latin `a`) composes
    // from that letter's strokes.
    if Drawing::of(font, lead_glyph).is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{lead}` has no strokes to compose ligatures from"),
        )
        .with_detail("glyph", lead)
        .with_hint("Draw its strokes, or run `glyph extract-strokes` on it, then compose again."));
    }
    let mut ops = Vec::new();
    let mut glyphs = Vec::new();
    let mut replaced = Vec::new();
    let mut skipped = Vec::new();
    for parts in ligature_sets(lead) {
        let name = parts.join("_");
        match compose_ligature(font, &parts) {
            Ok(mut glyph) => {
                if let Some(old) = font.glyphs.get(&name) {
                    // A replaced ligature keeps what is not its drawing.
                    glyph.unicodes = old.unicodes.clone();
                    glyph.ligature_kind = old.ligature_kind;
                    replaced.push(name.clone());
                }
                glyphs.push(name);
                ops.push(Op::RestoreGlyph { glyph });
            }
            Err(e) => skipped.push(Skipped {
                glyph: name,
                reason: e.message.clone(),
            }),
        }
    }
    if ops.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("no ligature of `{lead}` could be composed"),
        )
        .with_detail("glyph", lead)
        .with_hint("Add the letters they are made of (i, l, t, b, h, k, j), then compose again."));
    }
    Ok(Composition {
        op: Op::Batch {
            label: Some(format!("compose ligatures of {lead}")),
            ops,
        },
        glyphs,
        replaced,
        skipped,
    })
}

/// One ligature of `parts`, composed from the font's letters:
/// - each letter is set whole after the previous one's advance;
/// - a letter equal to the first hooks into the next letter, where the hook
///   covers none of that letter's pieces;
/// - a second lead letter's bar merges into the first one's.
///
/// The outline is expanded here, so the glyph can go into the font as it is.
pub fn compose_ligature(font: &Font, parts: &[String]) -> Result<Glyph> {
    let Some(lead) = parts.first() else {
        return Err(Error::new(
            ErrorCode::Validation,
            "a ligature needs letters",
        ));
    };
    for part in parts {
        let Some(glyph) = font.glyphs.get(part) else {
            return Err(Error::new(
                ErrorCode::NotFound,
                format!("the font has no `{part}` to compose from"),
            )
            .with_detail("glyph", part.as_str()));
        };
        if Drawing::of(font, glyph).is_empty() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("glyph `{part}` has no strokes to compose from"),
            )
            .with_detail("glyph", part.as_str()));
        }
    }
    let lead_glyph = font.glyph(lead)?;
    let pen = font.pen_of(lead_glyph).width;

    let mut strokes: Vec<Stroke> = Vec::new();
    let mut shapes = Vec::new();
    let mut placed = Vec::new();
    let mut x = 0.0;
    // The stroke whose end is the hook, which still has to run into the next
    // letter.
    let mut hook: Option<usize> = None;
    let mut bar: Option<usize> = None;
    for (i, part) in parts.iter().enumerate() {
        let glyph = font.glyph(part)?;
        let seen = parts[..i].iter().filter(|p| *p == part).count();
        let prefix = if seen == 0 {
            part.clone()
        } else {
            format!("{part}{}", seen + 1)
        };
        // The letter whole, where it stands in the ligature. A look-alike
        // linked to its letter lends that letter's drawing.
        let drawing = Drawing::of(font, glyph).moved(x, &prefix)?;
        let apart = drawing.other_ink(font)?;
        // Every piece is named here, so a piece added to `Drawing` cannot
        // be left out of the ligature silently.
        let Drawing {
            strokes: mut own,
            shapes: own_shapes,
            placed: own_placed,
        } = drawing;
        shapes.extend(own_shapes);
        placed.extend(own_placed);
        let is_lead = part == lead;
        if let Some(h) = hook.take() {
            if is_lead
                && let Some(b) = bar
                && let Some(own_bar) = own.iter().position(|s| s.role == StrokeRole::Crossbar)
            {
                let right = own[own_bar].skeleton.to_bezpath()?.bounding_box().x1;
                // The first bar, widened, draws this one too.
                if widen_bar(&mut strokes[b], right)? {
                    own.remove(own_bar);
                }
            }
            run_hook_into(&mut strokes[h], &mut own, &apart, pen)?;
        }
        let base = strokes.len();
        if is_lead && i + 1 < parts.len() {
            hook = find_hook(&own)?.map(|k| base + k);
        }
        if is_lead && bar.is_none() {
            bar = own
                .iter()
                .position(|s| s.role == StrokeRole::Crossbar)
                .map(|k| base + k);
        }
        strokes.extend(own);
        x += glyph.advance;
    }

    let mut glyph = Glyph::new(parts.join("_"), Vec::new(), x);
    glyph.status = lead_glyph.status;
    glyph.pen = lead_glyph.pen.clone();
    glyph.pen_scale = lead_glyph.pen_scale;
    glyph.strokes = strokes;
    glyph.shapes = shapes;
    glyph.components = placed;
    glyph.ligature_of = parts.to_vec();
    glyph.composed = true;
    // Its own ink, then what its marks draw where they are placed, in the way
    // that every glyph built from components keeps its outline.
    glyph.outline =
        crate::expand::expand_in(font, &glyph, &crate::expand::ExpandOptions::default())?;
    Ok(glyph)
}

/// One ligature of `parts` drawn as `glyph new --ligature-of` draws it. It
/// sets the letters' own drawings side by side, with every piece of each
/// (strokes, shapes, marks). Stroke ids are prefixed with the letter's
/// place, `p1-stem`. The ligature is as wide as the letters put together (in
/// a monospace font, one cell each). It follows the first letter's pen, so it
/// draws at the same weight as its letters. Nothing runs into the next
/// letter: a person edits it by hand later, or it stays as its letters are.
/// It is composed (`Glyph::composed`): it is drawn again whenever one of its
/// letters changes, until a hand edit makes it its own.
pub fn side_by_side_ligature(font: &Font, parts: &[String]) -> Result<Glyph> {
    let lead = parts.first().and_then(|p| font.glyphs.get(p));
    let scale = lead.and_then(|g| g.pen_scale).unwrap_or(1.0);
    side_by_side_ligature_at(font, parts, scale)
}

/// [`side_by_side_ligature`] for a ligature drawn with `pen_scale` of the
/// pen: its letters keep the white that this pen needs between them.
pub fn side_by_side_ligature_at(font: &Font, parts: &[String], pen_scale: f64) -> Result<Glyph> {
    let mut glyph = Glyph::new(parts.join("_"), Vec::new(), 0.0);
    let (places, advance) = letter_places(font, parts, pen_scale)?;
    for (i, part) in parts.iter().enumerate() {
        let g = font.glyph(part)?;
        // Each letter whole: its strokes, shapes and marks (the i's dot,
        // however it is drawn). A look-alike linked to its letter lends
        // that letter's drawing.
        Drawing::of(font, g)
            .moved(places[i], &format!("p{}", i + 1))?
            .add_to(&mut glyph);
        if glyph.pen.is_none() {
            glyph.pen = g.pen.clone();
        }
        if glyph.pen_scale.is_none() {
            glyph.pen_scale = g.pen_scale;
        }
    }
    glyph.advance = advance;
    glyph.ligature_of = parts.to_vec();
    glyph.status = if glyph.strokes.is_empty() && glyph.shapes.is_empty() {
        GlyphStatus::Placeholder
    } else if glyph.pen.is_some() {
        GlyphStatus::Designed
    } else {
        GlyphStatus::Derived
    };
    glyph.composed = glyph.status != GlyphStatus::Placeholder;
    glyph.outline =
        crate::expand::expand_in(font, &glyph, &crate::expand::ExpandOptions::default())?;
    Ok(glyph)
}

/// The least white between the body of a letter of a ligature and the ink
/// of the next letter, as a fraction of the pen width.
const LEAST_WHITE_IN_A_LIGATURE: f64 = 0.5;

/// A column of a letter holds part of its body when it holds more ink than
/// this many pen widths. A foot, a bar or an arm is one pen of ink in its
/// column; the two ends of a `c` are two.
const BODY_INK: f64 = 1.5;

/// The ink of a letter from side to side, and where its body begins and
/// ends: the part of it that is more than a foot, a bar or an arm hanging
/// out.
struct Body {
    ink_left: f64,
    ink_right: f64,
    body_left: f64,
    body_right: f64,
    /// The ink's left and right edge in each row of [`ROW`] units, from
    /// `rows_from` up; `None` in a row without ink.
    rows: Vec<Option<(f64, f64)>>,
    rows_from: f64,
}

/// The height of a row that the white between two letters is read in.
const ROW: f64 = 10.0;

impl Body {
    /// Read off the letter's outline, column by column from each side.
    /// `None` when the letter has no ink.
    fn of(glyph: &Glyph, pen: f64) -> Result<Option<Body>> {
        use kurbo::{PathEl, Point, Shape};
        // Every edge of the outline, as lines.
        let mut edges: Vec<(Point, Point)> = Vec::new();
        let mut bounds: Option<kurbo::Rect> = None;
        for contour in &glyph.outline {
            let path = contour.path.to_bezpath()?;
            if path.elements().is_empty() {
                continue;
            }
            let b = path.bounding_box();
            bounds = Some(bounds.map_or(b, |all| all.union(b)));
            let (mut first, mut at) = (Point::ZERO, Point::ZERO);
            kurbo::flatten(path.elements().iter().copied(), 0.5, |el| match el {
                PathEl::MoveTo(p) => {
                    first = p;
                    at = p;
                }
                PathEl::LineTo(p) => {
                    edges.push((at, p));
                    at = p;
                }
                PathEl::ClosePath => {
                    edges.push((at, first));
                    at = first;
                }
                _ => {}
            });
        }
        let Some(bounds) = bounds else {
            return Ok(None);
        };
        // How much ink the column at `x` holds: the length inside the
        // outline, by the winding of the edges that the column crosses.
        let ink_at = |x: f64| -> f64 {
            let mut crossings: Vec<(f64, i32)> = edges
                .iter()
                .filter(|(a, b)| (a.x <= x) != (b.x <= x))
                .map(|(a, b)| {
                    let t = (x - a.x) / (b.x - a.x);
                    (a.y + (b.y - a.y) * t, if b.x > a.x { 1 } else { -1 })
                })
                .collect();
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (mut winding, mut ink, mut from) = (0, 0.0, 0.0);
            for (y, turn) in crossings {
                if winding == 0 {
                    from = y;
                }
                winding += turn;
                if winding == 0 {
                    ink += y - from;
                }
            }
            ink
        };
        let step = 4.0;
        let columns = ((bounds.width() / step).ceil() as usize).max(1);
        let body_from = |from_left: bool| -> f64 {
            (0..=columns)
                .map(|i| {
                    let d = (i as f64 * step).min(bounds.width());
                    if from_left {
                        bounds.x0 + d
                    } else {
                        bounds.x1 - d
                    }
                })
                .find(|x| ink_at(*x) > BODY_INK * pen)
                .unwrap_or(if from_left { bounds.x0 } else { bounds.x1 })
        };
        let rows_from = (bounds.y0 / ROW).floor() * ROW;
        let count = ((bounds.y1 - rows_from) / ROW).ceil() as usize + 1;
        let rows = (0..count)
            .map(|i| {
                let y = rows_from + (i as f64 + 0.5) * ROW;
                edges
                    .iter()
                    .filter(|(a, b)| (a.y <= y) != (b.y <= y))
                    .map(|(a, b)| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y))
                    .fold(None, |span: Option<(f64, f64)>, x| {
                        Some(span.map_or((x, x), |(lo, hi)| (lo.min(x), hi.max(x))))
                    })
            })
            .collect();
        Ok(Some(Body {
            ink_left: bounds.x0,
            ink_right: bounds.x1,
            body_left: body_from(true),
            body_right: body_from(false),
            rows,
            rows_from,
        }))
    }

    /// The ink's edges in the rows within `reach` of the height `y`: the
    /// leftmost left edge and the rightmost right edge.
    fn near(&self, y: f64, reach: f64) -> Option<(f64, f64)> {
        let row = |y: f64| ((y - self.rows_from) / ROW).floor();
        let (from, to) = (row(y - reach).max(0.0) as usize, row(y + reach));
        if to < 0.0 {
            return None;
        }
        self.rows
            .iter()
            .take(to as usize + 1)
            .skip(from)
            .flatten()
            .fold(None, |span: Option<(f64, f64)>, (lo, hi)| {
                Some(span.map_or((*lo, *hi), |(a, b)| (a.min(*lo), b.max(*hi))))
            })
    }

    /// The least white between this letter and `next`, row by row, when
    /// `next` stands `apart` to the right of this letter's origin. A row of
    /// one letter is read against the rows of the other within `reach`, so
    /// that a foot just under a bar counts as beside it. `None` when no rows
    /// of the two face each other.
    fn white_before(&self, next: &Body, apart: f64, reach: f64) -> Option<f64> {
        (0..self.rows.len())
            .filter_map(|i| {
                let (_, right) = self.rows[i]?;
                let y = self.rows_from + (i as f64 + 0.5) * ROW;
                let (left, _) = next.near(y, reach)?;
                Some(apart + left - right)
            })
            .reduce(f64::min)
    }
}

/// Where each letter of a ligature stands, as the shift of its drawing, and
/// the ligature's advance.
///
/// Inside a ligature the letters are spaced as a word is: by their shapes.
/// In a proportional font each letter keeps its advance, and the font's own
/// kerning lies between two of them, as in the text that the ligature
/// replaces. In a monospace font the letters stand a cell apart in text,
/// whatever their shapes: a narrow `l` keeps a whole cell's white. A
/// ligature is one glyph, so nothing holds its letters to the cells. There
/// each letter takes the sides that the spacing rule gives its shape, and the
/// kern that the pair measures with those sides. The word then stands in the
/// middle of its cells. A word too wide for its cells keeps the cells.
fn letter_places(font: &Font, parts: &[String], pen_scale: f64) -> Result<(Vec<f64>, f64)> {
    let glyphs: Vec<&Glyph> = parts.iter().map(|p| font.glyph(p)).collect::<Result<_>>()?;
    let by_advance = |cell: Option<f64>| -> (Vec<f64>, f64) {
        let mut x = 0.0;
        let mut places = Vec::with_capacity(glyphs.len());
        for (i, g) in glyphs.iter().enumerate() {
            if i > 0 && cell.is_none() {
                x += crate::layout::kern_value(font, &parts[i - 1], &parts[i]);
            }
            places.push(x);
            x += g.advance;
        }
        (places, cell.map_or(x, |w| w * glyphs.len() as f64))
    };
    let Some(cell) = font.monospace else {
        return Ok(by_advance(None));
    };
    let rule = crate::spacing::font_rule(font);
    // Each letter as the rule would space it: its ink moved to the rule's
    // left side, in an advance of its ink and both sides.
    let mut spaced: Vec<Glyph> = Vec::with_capacity(glyphs.len());
    let mut ink_left: Vec<f64> = Vec::with_capacity(glyphs.len());
    for g in &glyphs {
        // A letter that an undo has just put back has its strokes and not
        // yet its outline: the record leaves the outline out, and it is
        // drawn at the end of the step. The letter is measured by its ink,
        // so it is drawn here. Measured without ink, every letter of the
        // word went back to its own cell after an undo.
        let drawn;
        let g: &Glyph = if g.outline.is_empty() && !g.strokes.is_empty() {
            let mut with_ink = (*g).clone();
            with_ink.outline =
                crate::expand::expand_in(font, g, &crate::expand::ExpandOptions::default())?;
            drawn = with_ink;
            &drawn
        } else {
            g
        };
        let (Some((left, right)), Some((wanted_left, wanted_right))) = (
            g.sidebearings()?,
            crate::spacing::sidebearings_for(font, g, &rule)?,
        ) else {
            return Ok(by_advance(Some(cell)));
        };
        let ink = g.advance - left - right;
        let mut as_spaced = g.clone();
        as_spaced.shift_x(wanted_left - left)?;
        as_spaced.advance = wanted_left + ink + wanted_right;
        ink_left.push(left - wanted_left);
        spaced.push(as_spaced);
    }
    // Between two letters: the kern that the pair wants, to the unit. A
    // table of kerns drops a pair under the smallest kern worth keeping;
    // here every pair is placed once, so none is dropped.
    //
    // The floor under it: a part of a letter that hangs out of its body (the
    // foot of `i`, the bar of `t`, the arm of `r`) may pass over or under
    // the part that hangs out of its neighbour, and never over the
    // neighbour's body. The foot of `i` under the bar of `t` reads as `it`;
    // the head of `l` over a `c` reads as `d`. A ligature may also be drawn
    // with a heavier pen than its letters, which closes what white is left,
    // so some white stays between a body and whatever faces it.
    let pen = font.style.pen.width;
    let least_white = pen * LEAST_WHITE_IN_A_LIGATURE;
    let mut kerns = Vec::with_capacity(spaced.len());
    for pair in spaced.windows(2) {
        let kern = crate::spacing::kern_wanted(font, &pair[0], &pair[1], &rule)?.unwrap_or(0.0);
        let (Some(left), Some(right)) = (Body::of(&pair[0], pen)?, Body::of(&pair[1], pen)?) else {
            kerns.push(kern);
            continue;
        };
        // With a kern of k, the right letter stands at the left one's
        // advance plus k.
        let floor = (left.body_right + least_white - right.ink_left)
            .max(left.ink_right + least_white - right.body_left)
            - pair[0].advance;
        // And where ink faces ink in a row, the white of the pen that the
        // ligature is drawn with: a heavier pen takes its growth out of
        // the white on both sides.
        let facing = least_white + pen * (pen_scale - 1.0).max(0.0);
        let rows = left
            .white_before(&right, pair[0].advance, pen / 2.0)
            .map_or(f64::NEG_INFINITY, |white| facing - white);
        kerns.push(kern.max(floor).max(rows));
    }
    let width: f64 = spaced.iter().map(|g| g.advance).sum::<f64>() + kerns.iter().sum::<f64>();
    let whole = cell * glyphs.len() as f64;
    if width > whole {
        return Ok(by_advance(Some(cell)));
    }
    let mut x = (whole - width) / 2.0;
    let mut places = Vec::with_capacity(spaced.len());
    for (i, g) in spaced.iter().enumerate() {
        places.push((x - ink_left[i]).round());
        x += g.advance + kerns.get(i).copied().unwrap_or(0.0);
    }
    Ok((places, whole))
}

/// How a ligature's drawing was made from its letters, read from the record
/// that each builder leaves in its stroke ids. `font add-ligatures --compose`
/// names a letter's strokes after the letter (`f-stem`, `f2-stem`). `glyph
/// new --ligature-of` names them after the letter's place (`p1-stem`). A
/// ligature drawn its own way, with no such strokes, is redrawn side by side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LigatureDrawing {
    /// The letters whole, side by side, nothing run into the next.
    SideBySide,
    /// The lead letter's hook run into the next letter, one bar shared
    /// ([`compose_ligature`]).
    Hooked,
}

pub fn ligature_drawing(glyph: &Glyph) -> LigatureDrawing {
    let hooked = glyph.ligature_of.first().is_some_and(|lead| {
        let prefix = format!("{lead}-");
        glyph.strokes.iter().any(|s| s.id.starts_with(&prefix))
    });
    if hooked {
        LigatureDrawing::Hooked
    } else {
        LigatureDrawing::SideBySide
    }
}

/// The prefix that the strokes of the letter at `i` carry in a ligature
/// drawn `way`.
fn part_prefix(way: LigatureDrawing, parts: &[String], i: usize) -> String {
    match way {
        LigatureDrawing::SideBySide => format!("p{}", i + 1),
        LigatureDrawing::Hooked => {
            let seen = parts[..i].iter().filter(|p| *p == &parts[i]).count();
            if seen == 0 {
                parts[i].clone()
            } else {
                format!("{}{}", parts[i], seen + 1)
            }
        }
    }
}

/// The ligature drawn again from its letters as they are now, in the way
/// that it was drawn ([`ligature_drawing`]). It keeps what is not its
/// drawing: its name, code points, kind and anchors. It is composed, so it
/// follows its letters from here on.
pub fn redraw_ligature(font: &Font, glyph: &Glyph) -> Result<Glyph> {
    if glyph.ligature_of.len() < 2 {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{}` is not a ligature of letters", glyph.name),
        )
        .with_detail("glyph", glyph.name.as_str())
        .with_hint("Name a ligature: `glyph show <name>` lists `ligature_of`."));
    }
    if crate::code_ligatures::is_code_glyph(glyph) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`{}` is a coding ligature, drawn across its cells",
                glyph.name
            ),
        )
        .with_detail("glyph", glyph.name.as_str())
        .with_hint("Run `font add-code-ligatures` to draw the coding ligatures again."));
    }
    let mut drawn = match ligature_drawing(glyph) {
        LigatureDrawing::SideBySide => match glyph.pen_scale {
            Some(scale) => side_by_side_ligature_at(font, &glyph.ligature_of, scale)?,
            None => side_by_side_ligature(font, &glyph.ligature_of)?,
        },
        LigatureDrawing::Hooked => compose_ligature(font, &glyph.ligature_of)?,
    };
    drawn.name = glyph.name.clone();
    drawn.unicodes = glyph.unicodes.clone();
    drawn.ligature_kind = glyph.ligature_kind;
    drawn.anchors = glyph.anchors.clone();
    // A ligature of a word that is on the grid of a monospace font stays
    // there: its advance is the cell, and its drawing spans its cells.
    if crate::code_ligatures::is_word_ligature(glyph) && font.monospace == Some(glyph.advance) {
        drawn.advance = glyph.advance;
    }
    // A pen or a pen scale that the ligature has is its own, whoever set
    // it: the letters lend theirs only to a ligature that has none. Drawn
    // again after a letter changed, 219 keyword ligatures set to a pen scale
    // of 1.25 came back at the scale of their first letter, or at none.
    if (glyph.pen.is_some() && drawn.pen != glyph.pen)
        || (glyph.pen_scale.is_some() && drawn.pen_scale != glyph.pen_scale)
    {
        if glyph.pen.is_some() {
            drawn.pen = glyph.pen.clone();
        }
        if glyph.pen_scale.is_some() {
            drawn.pen_scale = glyph.pen_scale;
        }
        drawn.outline =
            crate::expand::expand_in(font, &drawn, &crate::expand::ExpandOptions::default())?;
    }
    Ok(drawn)
}

/// A letter of a ligature that no longer matches the letter it was drawn
/// from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StalePart {
    /// The letter that the part was drawn from.
    pub letter: String,
    /// Where it stands in the ligature, counted from 1.
    pub place: usize,
    /// The prefix that its strokes carry (`p2`, `s2`).
    pub prefix: String,
    /// How many of the letter's own strokes (see [`stale_parts`]) the part
    /// no longer matches.
    pub differing: usize,
    /// How many of the letter's own strokes were compared.
    pub strokes: usize,
}

/// The letters that a ligature was drawn from and has fallen behind.
///
/// The check applies to a ligature that does not follow its letters (a hand
/// edit made it its own). For each part whose letter was drawn again since
/// the ligature was last in step with it ([`Glyph::ligature_by_hand`]), the
/// check compares the part with the letter as it is now, drawn the same way.
/// It compares stroke by stroke, after the shift that fits most of them.
///
/// A join may cut, stretch or replace the stroke by which a letter is
/// entered and the one by which it leaves (its first and last writing
/// strokes). So those are not compared while the letter has others. The
/// strokes between are the letter's own. A part that lacks one of them, or
/// draws one differently, was drawn from the older letter.
///
/// Some parts are not named:
/// - a part whose letter is drawn as it was when the ligature was last
///   edited differs on purpose;
/// - a ligature with no mark counts as in step with its letters as they
///   stand, until one of them is drawn again;
/// - a composed ligature already follows its letters.
pub fn stale_parts(font: &Font, glyph: &Glyph) -> Vec<StalePart> {
    if glyph.composed
        || glyph.ligature_of.len() < 2
        || glyph.strokes.is_empty()
        || crate::code_ligatures::is_code_glyph(glyph)
    {
        return Vec::new();
    }
    let Some(mark) = &glyph.ligature_by_hand else {
        return Vec::new();
    };
    // A letter that the font lacks leaves nothing to compare with; `check`
    // names it.
    let Ok(fresh) = redraw_ligature(font, glyph) else {
        return Vec::new();
    };
    let way = ligature_drawing(glyph);
    let mut out = Vec::new();
    for (i, letter) in glyph.ligature_of.iter().enumerate() {
        if !mark.letter_drawn_again(font, letter) {
            continue;
        }
        let prefix = part_prefix(way, &glyph.ligature_of, i);
        let dash = format!("{prefix}-");
        let group = |g: &Glyph| -> Vec<(String, Stroke)> {
            g.strokes
                .iter()
                .filter_map(|s| {
                    s.id.strip_prefix(&dash)
                        .map(|id| (id.to_owned(), s.clone()))
                })
                .collect()
        };
        let (old, new) = (group(glyph), group(&fresh));
        // A part that the ligature draws its own way is not compared with a
        // letter.
        if old.is_empty() || new.is_empty() {
            continue;
        }
        // The letter's own strokes: all but the dots, and also all but the
        // first and last of those while there are more than two.
        let pen = font
            .glyphs
            .get(letter)
            .map_or(0.0, |g| font.pen_of(g).width);
        let writing: Vec<&(String, Stroke)> = new
            .iter()
            .filter(|(_, s)| {
                s.skeleton
                    .to_bezpath()
                    .map(|p| p.bounding_box())
                    .is_ok_and(|b| b.width().max(b.height()) >= pen)
            })
            .collect();
        let own: Vec<&(String, Stroke)> = if writing.len() > 2 {
            writing[1..writing.len() - 1].to_vec()
        } else if writing.is_empty() {
            new.iter().collect()
        } else {
            writing
        };
        let find = |id: &str| old.iter().find(|(oid, _)| oid == id).map(|(_, s)| s);
        // The part moved whole when an earlier letter's width changed, and
        // a join may have moved an end of it. So the shift is the one that
        // most of its strokes agree on.
        let shifts: Vec<kurbo::Vec2> = new
            .iter()
            .filter_map(|(id, s)| {
                Some(
                    crate::ops::skeleton_start(&find(id)?.skeleton)?
                        - crate::ops::skeleton_start(&s.skeleton)?,
                )
            })
            .collect();
        let differing_under = |by: kurbo::Vec2| {
            own.iter()
                .filter(|(id, s)| match find(id) {
                    Some(o) => {
                        o.role != s.role
                            || !crate::ops::same_skeleton_shifted(&o.skeleton, &s.skeleton, by)
                    }
                    None => true,
                })
                .count()
        };
        let differing = shifts
            .iter()
            .map(|by| differing_under(*by))
            .min()
            .unwrap_or(own.len());
        if differing > 0 {
            out.push(StalePart {
                letter: letter.clone(),
                place: i + 1,
                prefix,
                differing,
                strokes: own.len(),
            });
        }
    }
    out
}

/// What `glyph redraw-ligature` would do: one batch that draws every named
/// ligature again from its letters. It also lists the ones that are already
/// drawn that way, and the ones that could not be drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Redraw {
    /// `None` when nothing needs drawing.
    pub op: Option<Op>,
    pub redrawn: Vec<String>,
    pub unchanged: Vec<String>,
    pub kept: Vec<Skipped>,
}

/// Draw one ligature again from its letters as they are now (see
/// [`redraw_ligature`]). A ligature that is already drawn that way does not
/// change.
pub fn redraw_op(font: &Font, name: &str) -> Result<Redraw> {
    let glyph = font.glyph(name)?;
    let fresh = redraw_ligature(font, glyph)?;
    Ok(redraw_of(vec![(glyph, Ok(fresh))]))
}

/// Draw every ligature of letters again from its letters as they are now:
/// one batch, one undo step. A ligature that its letters cannot draw is
/// kept, with the reason.
pub fn redraw_all_op(font: &Font) -> Redraw {
    let drawn: Vec<(&Glyph, Result<Glyph>)> = font
        .ordered_glyphs()
        .filter(|g| g.ligature_of.len() >= 2 && !crate::code_ligatures::is_code_glyph(g))
        .map(|g| (g, redraw_ligature(font, g)))
        .collect();
    redraw_of(drawn)
}

fn redraw_of(drawn: Vec<(&Glyph, Result<Glyph>)>) -> Redraw {
    let mut ops = Vec::new();
    let mut redraw = Redraw {
        op: None,
        redrawn: Vec::new(),
        unchanged: Vec::new(),
        kept: Vec::new(),
    };
    for (glyph, fresh) in drawn {
        match fresh {
            Ok(fresh) => {
                let same = glyph.composed
                    && fresh.strokes == glyph.strokes
                    && fresh.shapes == glyph.shapes
                    && fresh.components == glyph.components
                    && fresh.advance == glyph.advance;
                if same {
                    redraw.unchanged.push(glyph.name.clone());
                } else {
                    redraw.redrawn.push(glyph.name.clone());
                    ops.push(Op::RestoreGlyph { glyph: fresh });
                }
            }
            Err(e) => redraw.kept.push(Skipped {
                glyph: glyph.name.clone(),
                reason: e.message,
            }),
        }
    }
    if !ops.is_empty() {
        let label = match &redraw.redrawn[..] {
            [one] => format!("redraw ligature {one} from its letters"),
            many => format!("redraw {} ligatures from their letters", many.len()),
        };
        redraw.op = Some(Op::Batch {
            label: Some(label),
            ops,
        });
    }
    redraw
}

/// Compose again every composed ligature that has a letter that `op`
/// changed, and make those ligatures part of the change. They join the
/// reply, and the inverse puts each back as it was. A hand edit to a
/// composed ligature keeps the edit, and the ligature stops being composed.
/// `ops::apply` calls this after every op.
pub(crate) fn follow_letters(
    font: &mut Font,
    op: &Op,
    before: Option<Glyph>,
    reply: Reply,
    inverse: Op,
    following: &mut crate::dependents::Following,
) -> Result<(Reply, Op)> {
    // Each op of a batch was already followed when it applied.
    if matches!(op, Op::Batch { .. }) {
        return Ok((reply, inverse));
    }
    let mut inverse = inverse;
    if let Some(before) = before
        && let Some(g) = font.glyphs.get_mut(&before.name)
    {
        g.composed = false;
        inverse = Op::RestoreGlyph { glyph: before };
    }
    let changed: Vec<String> = match &reply {
        Reply::Changed { glyphs } => glyphs.clone(),
        Reply::Glyph { glyph } => vec![glyph.name.clone()],
    };
    // A letter drawn from a changed one (the Cyrillic `а` linked to the
    // Latin `a`, a letter with it as a part) changed with it, and so do the
    // ligatures composed from that letter.
    // Each round reads only the glyphs that refer to the letters that the
    // last round added. A glyph built on an earlier letter was added with it.
    let mut drawn_from_changed: std::collections::BTreeSet<String> =
        changed.iter().cloned().collect();
    let mut newest: Vec<String> = changed.clone();
    loop {
        let more: Vec<String> = following
            .users_of(font, newest.iter().map(String::as_str))
            .into_iter()
            .filter(|n| {
                font.glyphs.get(n).is_some_and(|g| {
                    !g.baked
                        && !drawn_from_changed.contains(&g.name)
                        && g.components.iter().any(|c| {
                            drawn_from_changed.contains(&c.base)
                                && !crate::parts::is_mark(font, &c.base)
                        })
                })
            })
            .collect();
        if more.is_empty() {
            break;
        }
        drawn_from_changed.extend(more.iter().cloned());
        newest = more;
    }
    let changed_set: std::collections::BTreeSet<&str> =
        changed.iter().map(String::as_str).collect();
    // A batch that puts recorded glyphs back (an undo, a redo) puts a
    // ligature back as the font held it. That ligature is not drawn again
    // when the batch puts one of its letters back. Drawn again then, the
    // ligature replaced the recorded one, and it was measured in a font that
    // was put back only in part: after the undo of a new cell width, 162 of
    // 249 keyword ligatures had letters 1 to 18 units from their places.
    let stale: Vec<String> = following
        .users_of(font, drawn_from_changed.iter().map(String::as_str))
        .into_iter()
        .filter(|n| !following.put_back_by_the_batch.contains(n))
        .filter(|n| {
            font.glyphs.get(n).is_some_and(|g| {
                g.composed
                    && !changed_set.contains(g.name.as_str())
                    && (g.ligature_of.iter().any(|p| drawn_from_changed.contains(p))
                        || g.run_piece.as_ref().is_some_and(|p| {
                            drawn_from_changed.contains(&p.of)
                                || drawn_from_changed.contains(&p.run)
                        }))
            })
        })
        .collect();
    let mut restores = Vec::new();
    for name in &stale {
        let Some(prev) = font.glyphs.get(name).cloned() else {
            continue;
        };
        // A letter that can no longer compose (deleted, emptied) leaves the
        // ligature as it was, and `check` names what is missing.
        // A coding ligature or run piece is drawn its own way.
        let redrawn = if crate::code_ligatures::is_code_glyph(&prev) {
            crate::code_ligatures::redraw(font, &prev).map(|mut glyph| {
                glyph.name = prev.name.clone();
                glyph.unicodes = prev.unicodes.clone();
                glyph.ligature_kind = prev.ligature_kind;
                glyph.anchors = prev.anchors.clone();
                glyph
            })
        } else {
            // The way that it was drawn: side by side, or with the hook run in.
            redraw_ligature(font, &prev)
        };
        let Ok(glyph) = redrawn else {
            continue;
        };
        font.insert_glyph(glyph);
        restores.push(Op::RestoreGlyph { glyph: prev });
    }
    if restores.is_empty() {
        return Ok((reply, inverse));
    }
    let reply = match reply {
        Reply::Changed { mut glyphs } => {
            glyphs.extend(
                stale
                    .iter()
                    .filter(|n| !glyphs.contains(n))
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            Reply::Changed { glyphs }
        }
        glyph => glyph,
    };
    let mut ops = vec![inverse];
    ops.extend(restores);
    Ok((reply, Op::Batch { label: None, ops }))
}

/// The composed ligature that an op edits by hand, as it is before the edit,
/// so that `follow_letters` can turn composing off and undo can turn it back
/// on.
pub(crate) fn hand_edited(font: &Font, op: &Op) -> Option<Glyph> {
    let name = edited_by_hand(op)?;
    font.glyphs.get(name).filter(|g| g.composed).cloned()
}

impl crate::model::LigatureByHand {
    /// Whether `letter` was drawn again since the mark was set, so that its
    /// drawing differs from the one that the mark keeps. A letter that the
    /// mark does not keep counts as drawn again. A letter that the font lacks
    /// does not, and `check` names it.
    pub fn letter_drawn_again(&self, font: &Font, letter: &str) -> bool {
        font.glyphs.get(letter).is_some_and(|g| {
            self.letter_drawings
                .get(letter)
                .is_none_or(|was| *was != crate::join_marks::drawing_of(g))
        })
    }
}

/// Whether `glyph` is a ligature of letters drawn its own way, the kind
/// that the hand mark ([`Glyph::ligature_by_hand`]) is about. A coding
/// ligature is drawn across its cells and compared with nothing.
fn ligature_of_letters(glyph: &Glyph) -> bool {
    glyph.ligature_of.len() >= 2 && !crate::code_ligatures::is_code_glyph(glyph)
}

/// The drawing of each letter of `glyph` as it stands, by glyph name.
fn letter_drawings(font: &Font, glyph: &Glyph) -> std::collections::BTreeMap<String, String> {
    glyph
        .ligature_of
        .iter()
        .filter_map(|l| {
            font.glyphs
                .get(l)
                .map(|g| (l.clone(), crate::join_marks::drawing_of(g)))
        })
        .collect()
}

/// The glyph that `op` draws again, if it draws one: an edit to its ink, or
/// a glyph put back whole (undo, a run's restore).
fn drawn_again_by(op: &Op) -> Option<&str> {
    match op {
        Op::RestoreGlyph { glyph } => Some(glyph.name.as_str()),
        _ => ink_edited_by_hand(op).map(String::as_str),
    }
}

/// The glyph that an op edits by hand in its ink or its letters: the edit
/// that makes a ligature of letters the person's. Spacing does not count,
/// because spacing runs set it (as `cursive::mark_hand_form` leaves spacing
/// out).
fn ink_edited_by_hand(op: &Op) -> Option<&String> {
    match op {
        Op::SetStrokes { glyph, .. }
        | Op::TransformGlyph { glyph, .. }
        | Op::SetSegmentCurve { glyph, .. }
        | Op::SetGlyphPen { glyph, .. }
        | Op::SetGlyphApex { glyph, .. }
        | Op::SetLigature { glyph, .. }
        | Op::SetComponents { glyph, .. }
        | Op::SetShapes { glyph, .. }
        | Op::Bake { glyph }
        | Op::Unbake { glyph }
        | Op::ExtractStrokes { glyph }
        | Op::SetOutline { glyph, .. } => Some(glyph),
        _ => None,
    }
}

/// Whether `glyph` is a ligature of letters drawn by hand that has no
/// mark yet, and `letter` is one of its letters.
fn unmarked_ligature_of(glyph: &Glyph, letter: &str) -> bool {
    !glyph.composed
        && glyph.ligature_by_hand.is_none()
        && ligature_of_letters(glyph)
        && glyph.ligature_of.iter().any(|l| l == letter)
}

/// What [`mark_hand_ligature`] reads before `op` applies.
pub(crate) struct HandBefore {
    /// The letter that `op` draws again and its drawing as it was, when it
    /// is a letter of a ligature drawn by hand that carries no mark yet.
    letter: Option<(String, String)>,
    /// The ligature of letters that `op` edits by hand, as it was. Undo puts
    /// it back whole, with its mark as it was.
    edited: Option<Glyph>,
}

/// Read two things before `op` applies.
///
/// The first is the glyph that the op draws again, with that glyph's drawing
/// as it is. This is read when the glyph is a letter of a ligature drawn by
/// hand that carries no mark yet. Once the op has applied,
/// [`mark_hand_ligature`] can then mark such a ligature with the letter as
/// it was (see [`Glyph::ligature_by_hand`]).
///
/// The second is the ligature of letters that the op edits by hand, as it
/// is.
///
/// Nothing is read while a change is put back (undo): its glyphs come back
/// as recorded, marks and all.
pub(crate) fn letter_before(
    font: &Font,
    op: &Op,
    following: &mut crate::dependents::Following,
) -> HandBefore {
    let nothing = HandBefore {
        letter: None,
        edited: None,
    };
    if following.puts_back {
        return nothing;
    }
    let edited = ink_edited_by_hand(op)
        .and_then(|name| font.glyphs.get(name))
        .filter(|g| ligature_of_letters(g))
        .cloned();
    let letter = drawn_again_by(op).and_then(|name| {
        let letter = font.glyphs.get(name)?;
        let unmarked = following.users_of(font, [name]).into_iter().any(|u| {
            font.glyphs
                .get(&u)
                .is_some_and(|g| unmarked_ligature_of(g, name))
        });
        unmarked.then(|| (name.to_owned(), crate::join_marks::drawing_of(letter)))
    });
    HandBefore { letter, edited }
}

/// Mark the ligature of letters that `op` edited by hand as the person's, in
/// step with its letters as they stand.
///
/// Where `op` drew a letter again, also mark every ligature of that letter
/// that was drawn by hand and had no mark yet. `before` holds the letter and
/// its earlier drawing, from [`letter_before`]. The mark records the letter
/// as it was, so from now on the ligature counts as left behind, and `glyph
/// review` can name the letter.
///
/// The marked glyphs join the reply. The inverse puts each marked glyph back
/// as it was, so undo restores the font as it was. `ops::apply_following`
/// calls this after every op, as it calls `cursive::mark_hand_form`. Undo
/// puts glyphs back as recorded and marks nothing (see
/// `dependents::Following::puts_back`).
pub(crate) fn mark_hand_ligature(
    font: &mut Font,
    before: HandBefore,
    following: &mut crate::dependents::Following,
    reply: Reply,
    inverse: Op,
) -> (Reply, Op) {
    let mut restores = Vec::new();
    if let Some(was) = before.edited
        && let Some(g) = font.glyphs.get(&was.name)
    {
        let letter_drawings = letter_drawings(font, g);
        let mark = Some(crate::model::LigatureByHand { letter_drawings });
        if let Some(g) = font.glyphs.get_mut(&was.name)
            && g.ligature_by_hand != mark
        {
            g.ligature_by_hand = mark;
            if was.ligature_by_hand != g.ligature_by_hand {
                restores.push(Op::RestoreGlyph { glyph: was });
            }
        }
    }
    let with_restores = |inverse: Op, restores: Vec<Op>| {
        if restores.is_empty() {
            return inverse;
        }
        let mut ops = vec![inverse];
        ops.extend(restores);
        Op::Batch { label: None, ops }
    };
    let Some((letter, was)) = before.letter else {
        return (reply, with_restores(inverse, restores));
    };
    if font
        .glyphs
        .get(&letter)
        .is_none_or(|g| crate::join_marks::drawing_of(g) == was)
    {
        return (reply, with_restores(inverse, restores));
    }
    let marked: Vec<String> = following
        .users_of(font, [letter.as_str()])
        .into_iter()
        .filter(|u| {
            font.glyphs
                .get(u)
                .is_some_and(|g| unmarked_ligature_of(g, &letter))
        })
        .collect();
    for name in &marked {
        let Some(g) = font.glyphs.get(name) else {
            continue;
        };
        let prev = g.clone();
        let mut letter_drawings = letter_drawings(font, g);
        letter_drawings.insert(letter.clone(), was.clone());
        if let Some(g) = font.glyphs.get_mut(name) {
            g.ligature_by_hand = Some(crate::model::LigatureByHand { letter_drawings });
            restores.push(Op::RestoreGlyph { glyph: prev });
        }
    }
    let inverse = with_restores(inverse, restores);
    match reply {
        Reply::Changed { mut glyphs } if !marked.is_empty() => {
            let new: Vec<String> = marked.into_iter().filter(|n| !glyphs.contains(n)).collect();
            glyphs.extend(new);
            (Reply::Changed { glyphs }, inverse)
        }
        reply => (reply, inverse),
    }
}

/// The glyph that an op edits by hand (its strokes, shapes, outline, pen,
/// spacing or parts), if it edits one.
pub(crate) fn edited_by_hand(op: &Op) -> Option<&String> {
    let name = match op {
        Op::SetStrokes { glyph, .. }
        | Op::TransformGlyph { glyph, .. }
        | Op::SetSegmentCurve { glyph, .. }
        | Op::SetGlyphPen { glyph, .. }
        | Op::SetGlyphApex { glyph, .. }
        | Op::SetAdvance { glyph, .. }
        | Op::SetSidebearings { glyph, .. }
        | Op::SetLigature { glyph, .. }
        | Op::SetComponents { glyph, .. }
        | Op::SetShapes { glyph, .. }
        | Op::Bake { glyph }
        | Op::Unbake { glyph }
        | Op::ExtractStrokes { glyph }
        | Op::DeriveGlyph { glyph }
        | Op::SetOutline { glyph, .. } => glyph,
        _ => return None,
    };
    Some(name)
}

/// The stroke whose free end is the highest: the f's hook.
fn find_hook(strokes: &[Stroke]) -> Result<Option<usize>> {
    let mut best: Option<(usize, f64)> = None;
    for (i, s) in strokes.iter().enumerate() {
        let path = s.skeleton.to_bezpath()?;
        if is_closed(&path) {
            continue;
        }
        let Some((start, end)) = ends(&path) else {
            continue;
        };
        let top = start.y.max(end.y);
        if best.is_none_or(|(_, y)| top > y) {
            best = Some((i, top));
        }
    }
    Ok(best.map(|(i, _)| i))
}

/// Carry the hook on into the next letter's body. When the body reaches the
/// hook's height (l, b, h, k, another f), the hook runs level into it. When
/// the body is lower (t), the hook turns down into its top.
///
/// Some stems rise over the hook by less than a pen width: the ascender of l,
/// b, h or k, drawn half a pen width over the f's hook. Such a stem would
/// stick out slightly above the hook whenever the pen draws level strokes
/// thinner than upright ones. So the stem stops at the hook instead, and the
/// hook turns down into it. The hook's edge is then the ligature's top,
/// whatever the pen.
///
/// The hook's path must stay a pen width clear of every piece of the letter
/// that stands apart from its body. Those pieces are the i's and j's dots,
/// an accent, a shape or a mark, all of them in `apart` or apart from the
/// body's strokes. Where the path would run through one, the hook keeps its
/// own end and the letters stand side by side.
fn run_hook_into(
    hook: &mut Stroke,
    next: &mut [Stroke],
    apart: &[BezPath],
    pen: f64,
) -> Result<()> {
    let mut path = hook.skeleton.to_bezpath()?;
    let Some((start, end)) = ends(&path) else {
        return Ok(());
    };
    let flipped = start.y > end.y;
    if flipped {
        path = path.reverse_subpaths();
    }
    let Some((_, tip)) = ends(&path) else {
        return Ok(());
    };
    let hy = tip.y;

    let paths = next
        .iter()
        .map(|s| s.skeleton.to_bezpath())
        .collect::<Result<Vec<_>>>()?;
    let body = body_of(&paths, pen);
    let mut keep_clear: Vec<(Point, Point)> = Vec::new();
    let mut points = Vec::new();
    for (p, in_body) in paths.iter().zip(&body) {
        if !in_body {
            keep_clear.extend(segments(p));
            continue;
        }
        kurbo::flatten(p.elements().iter().copied(), 0.5, |el| match el {
            PathEl::MoveTo(q) | PathEl::LineTo(q) => points.push(Some(q)),
            PathEl::ClosePath => points.push(None),
            _ => {}
        });
        points.push(None);
    }
    for p in apart {
        keep_clear.extend(segments(p));
    }
    let top = points
        .iter()
        .flatten()
        .map(|p| p.y)
        .fold(f64::NEG_INFINITY, f64::max);
    if !top.is_finite() {
        return Ok(());
    }
    // The hook's path into the letter, from the hook's tip.
    let mut way = BezPath::new();
    way.move_to(tip);
    // The stem that stops at the hook rather than standing over it: its
    // index, which end is its top, and that end moved down to the hook.
    let mut trimmed: Option<(usize, bool, Point)> = None;
    if top >= hy - 1.0 {
        // Level into the first point of the letter at the hook's height.
        let mut reach = f64::INFINITY;
        for pair in points.windows(2) {
            let (Some(a), Some(b)) = (pair[0], pair[1]) else {
                continue;
            };
            if (a.y - hy) * (b.y - hy) <= 0.0 && (a.y - b.y).abs() > 1e-9 {
                reach = reach.min(a.x + (hy - a.y) / (b.y - a.y) * (b.x - a.x));
            } else if a.y >= hy {
                reach = reach.min(a.x);
            }
        }
        if reach.is_finite() && reach > tip.x {
            way.line_to((reach, hy));
            if top > hy + 1.0
                && top - hy <= pen
                && let Some((k, at_start)) = stem_top_at(&paths, &body, reach, top)
            {
                trimmed = Some((k, at_start, Point::new(reach, hy)));
                // A little into the stem, so the two meet without a seam.
                way.line_to((reach, hy - pen / 4.0));
            }
        }
    } else {
        // Down into the top of the letter, round at the turn.
        let Some(target) = points
            .iter()
            .flatten()
            .filter(|p| p.y >= top - 0.5)
            .min_by(|a, b| a.x.total_cmp(&b.x))
            .copied()
        else {
            return Ok(());
        };
        let r = pen.min(hy - target.y).min(target.x - tip.x);
        if r > 1.0 {
            way.line_to((target.x - r, hy));
            let k = r * 0.448;
            way.curve_to((target.x - k, hy), (target.x, hy - k), (target.x, hy - r));
        } else {
            way.line_to((target.x, hy));
        }
        // A little into the stem, so the two meet without a seam.
        way.line_to((target.x, target.y - pen / 4.0));
    }
    let way_segments = segments(&way);
    if way_segments.iter().any(|&(a0, a1)| {
        keep_clear
            .iter()
            .any(|&(b0, b1)| within(a0, a1, b0, b1, pen))
    }) {
        return Ok(());
    }
    path.extend(way.elements().iter().skip(1).copied());
    if flipped {
        std::mem::swap(&mut hook.start, &mut hook.end);
    }
    hook.skeleton = SvgPath::from_bezpath(&path);
    hook.end = Some(Terminal::Butt);
    if let Some((k, at_start, to)) = trimmed {
        let mut stem = paths[k].clone();
        let mut els = stem.elements().to_vec();
        let i = if at_start { 0 } else { els.len() - 1 };
        els[i] = match els[i] {
            PathEl::MoveTo(_) => PathEl::MoveTo(to),
            _ => PathEl::LineTo(to),
        };
        stem = BezPath::from_vec(els);
        next[k].skeleton = SvgPath::from_bezpath(&stem);
    }
    Ok(())
}

/// The body stroke whose top end stands at `top`, on a straight upright run
/// at `x` (the ascender of l): its index, and whether that end is its start.
fn stem_top_at(paths: &[BezPath], body: &[bool], x: f64, top: f64) -> Option<(usize, bool)> {
    paths
        .iter()
        .zip(body)
        .enumerate()
        .find_map(|(k, (p, in_body))| {
            if !in_body || is_closed(p) {
                return None;
            }
            let els = p.elements();
            let first = match els.first()? {
                PathEl::MoveTo(q) => *q,
                _ => return None,
            };
            let (start_line, end_line) = match (els.get(1)?, els.last()?) {
                (PathEl::LineTo(a), PathEl::LineTo(b)) => (Some(*a), Some(*b)),
                (PathEl::LineTo(a), _) => (Some(*a), None),
                (_, PathEl::LineTo(b)) => (None, Some(*b)),
                _ => (None, None),
            };
            let upright_at = |end: Point, other: Point| {
                (end.y - top).abs() <= 0.5
                    && (end.x - x).abs() <= 0.5
                    && (other.x - end.x).abs() <= 0.5
            };
            if let Some(next) = start_line
                && upright_at(first, next)
            {
                return Some((k, true));
            }
            let before = match els.get(els.len().checked_sub(2)?)? {
                PathEl::MoveTo(q) | PathEl::LineTo(q) => *q,
                PathEl::CurveTo(_, _, q) | PathEl::QuadTo(_, q) => *q,
                PathEl::ClosePath => return None,
            };
            end_line
                .filter(|end| upright_at(*end, before))
                .map(|_| (k, false))
        })
}

/// Which of a letter's strokes make its body: the one that reaches lowest,
/// and every stroke near enough to it for one pen to join them. The rest
/// stand apart (a dot over a stem).
fn body_of(paths: &[BezPath], pen: f64) -> Vec<bool> {
    let segs: Vec<Vec<(Point, Point)>> = paths.iter().map(segments).collect();
    let lowest = paths
        .iter()
        .enumerate()
        .map(|(i, p)| (i, p.bounding_box().y0))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i);
    let mut body = vec![false; paths.len()];
    let Some(lowest) = lowest else {
        return body;
    };
    body[lowest] = true;
    let mut grew = true;
    while grew {
        grew = false;
        for i in 0..paths.len() {
            if body[i] {
                continue;
            }
            let touches = (0..paths.len()).filter(|&j| body[j]).any(|j| {
                segs[i].iter().any(|&(a0, a1)| {
                    segs[j]
                        .iter()
                        .any(|&(b0, b1)| within(a0, a1, b0, b1, pen / 2.0))
                })
            });
            if touches {
                body[i] = true;
                grew = true;
            }
        }
    }
    body
}

/// The path flattened to straight segments, each subpath closed where it
/// closes. A path of one point is one segment of no length.
fn segments(path: &BezPath) -> Vec<(Point, Point)> {
    let mut out = Vec::new();
    let mut first: Option<Point> = None;
    let mut last: Option<Point> = None;
    // A subpath that is only a move still marks a point of ink.
    let mut bare = false;
    kurbo::flatten(path.elements().iter().copied(), 0.5, |el| match el {
        PathEl::MoveTo(p) => {
            if bare && let Some(a) = last {
                out.push((a, a));
            }
            first = Some(p);
            last = Some(p);
            bare = true;
        }
        PathEl::LineTo(p) => {
            if let Some(a) = last {
                out.push((a, p));
            }
            last = Some(p);
            bare = false;
        }
        PathEl::ClosePath => {
            if let (Some(a), Some(b)) = (last, first) {
                out.push((a, b));
            }
            last = first;
            bare = false;
        }
        _ => {}
    });
    if bare && let Some(a) = last {
        out.push((a, a));
    }
    out
}

/// Whether two segments come within `d` of each other.
fn within(a0: Point, a1: Point, b0: Point, b1: Point, d: f64) -> bool {
    let cross = |o: Point, a: Point, b: Point| (a - o).cross(b - o);
    let crossing =
        cross(a0, a1, b0) * cross(a0, a1, b1) < 0.0 && cross(b0, b1, a0) * cross(b0, b1, a1) < 0.0;
    crossing
        || to_segment(a0, b0, b1) <= d
        || to_segment(a1, b0, b1) <= d
        || to_segment(b0, a0, a1) <= d
        || to_segment(b1, a0, a1) <= d
}

/// The distance from `p` to the segment `a`–`b`.
fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let ab = b - a;
    let len2 = ab.hypot2();
    let t = if len2 > 1e-12 {
        ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p - (a + ab * t)).hypot()
}

/// Stretch a level bar to `right`, when it is one straight line. False when
/// it is not, and then the two bars stay as drawn.
fn widen_bar(bar: &mut Stroke, right: f64) -> Result<bool> {
    let path = bar.skeleton.to_bezpath()?;
    let b = path.bounding_box();
    let straight = path
        .elements()
        .iter()
        .all(|el| matches!(el, PathEl::MoveTo(_) | PathEl::LineTo(_)));
    if !straight || b.height() > 1.0 {
        return Ok(false);
    }
    let y = (b.y0 + b.y1) / 2.0;
    let mut wide = BezPath::new();
    wide.move_to((b.x0, y));
    wide.line_to((right.max(b.x1), y));
    bar.skeleton = SvgPath::from_bezpath(&wide);
    Ok(true)
}

fn is_closed(path: &BezPath) -> bool {
    path.elements()
        .iter()
        .any(|el| matches!(el, PathEl::ClosePath))
}

/// First and last point of the path's first subpath.
fn ends(path: &BezPath) -> Option<(Point, Point)> {
    let mut start = None;
    let mut end = None;
    for el in path.elements() {
        match el {
            PathEl::MoveTo(p) => {
                if start.is_some() {
                    break;
                }
                start = Some(*p);
                end = Some(*p);
            }
            PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => end = Some(*p),
            PathEl::ClosePath => {}
        }
    }
    Some((start?, end?))
}

// Why not the CLI or the UI: moves up to the CLI: `glyph show` gives each stroke's skeleton,
// and cli.rs checks the dot of f_i and the one bar of ff. The hook ends, a dot drawn as a
// shape and a skipped letter are not there yet.
#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use crate::model::Metrics;

    fn latin() -> Font {
        let t = crate::template::builtin("latin-basic").expect("latin-basic exists");
        Font::from_template("Test", "Regular", Metrics::default(), Some(&t)).expect("seeds")
    }

    fn names(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn f_i_keeps_the_dot_and_the_hook_keeps_its_end() {
        let font = latin();
        let g = compose_ligature(&font, &names(&["f", "i"])).expect("composes");
        assert!(g.strokes.iter().any(|s| s.id == "i-dot"), "{:?}", g.strokes);
        // Turning down into the stem would run through the dot.
        let hook = g.strokes.iter().find(|s| s.id == "f-stem").expect("hook");
        let f = font.glyph("f").expect("f");
        assert_eq!(
            hook.skeleton.to_bezpath().expect("path"),
            f.strokes[0].skeleton.to_bezpath().expect("path")
        );
        assert_eq!(g.advance, f.advance + font.glyph("i").expect("i").advance);
        assert!(!g.outline.is_empty());
    }

    #[test]
    fn f_t_turns_the_hook_into_the_stem() {
        let font = latin();
        let g = compose_ligature(&font, &names(&["f", "t"])).expect("composes");
        let hook = g.strokes.iter().find(|s| s.id == "f-stem").expect("hook");
        let (_, end) = ends(&hook.skeleton.to_bezpath().expect("path")).expect("ends");
        let f_advance = font.glyph("f").expect("f").advance;
        // Onto t's stem, where t stands after f.
        let t = font.glyph("t").expect("t");
        let (t_top, _) = ends(&t.strokes[0].skeleton.to_bezpath().expect("path")).expect("ends");
        assert!((end.x - (f_advance + t_top.x)).abs() < 1e-6, "{end:?}");
        assert!(end.y <= t_top.y + 1e-6, "{end:?} under t's top {t_top:?}");
    }

    #[test]
    fn f_l_runs_the_hook_level_into_the_stem() {
        let font = latin();
        let g = compose_ligature(&font, &names(&["f", "l"])).expect("composes");
        let hook = g.strokes.iter().find(|s| s.id == "f-stem").expect("hook");
        let path = hook.skeleton.to_bezpath().expect("path");
        // Level at the hook's height as far as the stem, then a little down
        // into it.
        let reach = path
            .elements()
            .iter()
            .filter_map(|e| match e {
                PathEl::LineTo(p) if (p.y - 710.0).abs() < 1e-6 => Some(p.x),
                _ => None,
            })
            .fold(f64::MIN, f64::max);
        assert!(reach > 320.0, "{path:?}");
        let (_, end) = ends(&path).expect("ends");
        assert!((end.x - reach).abs() < 1e-6 && end.y < 710.0, "{end:?}");
        // The l's stem, which stood over the hook by half a pen width, stops
        // at it. The hook's edge is the ligature's top, whatever the pen.
        let stem = g.strokes.iter().find(|s| s.id == "l-stem").expect("stem");
        let top = stem.skeleton.to_bezpath().expect("path").bounding_box().y1;
        assert!((top - 710.0).abs() < 1e-6, "{top}");
    }

    #[test]
    fn a_dot_drawn_as_a_shape_keeps_the_hook_clear() {
        let mut font = latin();
        let i = font.glyphs.get_mut("i").expect("i");
        i.strokes.retain(|s| s.id != "dot");
        i.shapes.push(crate::model::Shape::Circle {
            cx: 90.0,
            cy: 640.0,
            r: 45.0,
        });
        let g = compose_ligature(&font, &names(&["f", "i"])).expect("composes");
        let f_advance = font.glyph("f").expect("f").advance;
        assert_eq!(
            g.shapes,
            vec![crate::model::Shape::Circle {
                cx: 90.0 + f_advance,
                cy: 640.0,
                r: 45.0,
            }]
        );
        let hook = g.strokes.iter().find(|s| s.id == "f-stem").expect("hook");
        let f = font.glyph("f").expect("f");
        assert_eq!(
            hook.skeleton.to_bezpath().expect("path"),
            f.strokes[0].skeleton.to_bezpath().expect("path")
        );
    }

    #[test]
    fn f_f_shares_one_bar() {
        let font = latin();
        let g = compose_ligature(&font, &names(&["f", "f"])).expect("composes");
        let bars: Vec<_> = g
            .strokes
            .iter()
            .filter(|s| s.role == StrokeRole::Crossbar)
            .collect();
        assert_eq!(bars.len(), 1);
    }

    #[test]
    fn a_missing_letter_is_skipped_with_its_reason() {
        let mut font = latin();
        font.remove_glyph("k");
        let c = compose_ligatures(&font, "f").expect("composes the rest");
        assert_eq!(c.skipped.len(), 1);
        assert_eq!(c.skipped[0].glyph, "f_k");
    }
}
