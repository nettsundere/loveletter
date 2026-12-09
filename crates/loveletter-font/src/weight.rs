//! Draw a style at another weight, starting from this one, as one change.
//! The change covers the pen, the outlines that no pen draws, and the
//! spacing together.
//!
//! The contradiction: a heavier style needs thicker stems, but a letter
//! with many stems close together (m, w, ш, Ж) has no room for them. With
//! the full gain its counters clog, and it looks fat beside the n. The
//! answer differs glyph by glyph: every glyph's stems grow by as much as
//! its own counters allow. A counter keeps the same fraction of its white
//! as the n's counter does (the H's, for a capital). So a letter whose
//! counters are two thirds of the n's gains two thirds of the weight. The
//! glyph records this as a pen scale, a multiple of the style's pen
//! (`pen_scale`), not as a pen of its own. A later change of the style's
//! pen then reaches the glyph in step. The skeleton, which the family
//! shares, is not touched.
//!
//! One rule draws every glyph at the new weight: the glyph grows by its own
//! step, `1 + (scale - 1) * share`. A glyph that follows the style's pen
//! keeps that step as its pen scale on the new pen. A glyph with a pen of
//! its own has that pen grown by the same step.
//!
//! A glyph that no pen draws (a baked wordmark, a traced sign) grows the
//! same way. Its outline is offset by half the stem's gain. Where its ink
//! stood on a line of the font (the baseline, the x-height, the cap height),
//! it stays on that line.
//!
//! The spacing keeps the designer's choices and the rhythm of the type. The
//! white between letters keeps step with the white inside them, so every
//! sidebearing changes as the n's counter does. The Bolds of shipping
//! families are set a little tighter than their Regulars, by about as much.

use kurbo::{Affine, BezPath, Shape};
use serde::Serialize;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;

use crate::expand::boolean::{Polygon, flatten_rings};
use crate::measure::ink_runs_at_y;
use crate::model::{Contour, Font, Glyph, GlyphStatus, SvgPath};
use crate::ops::Op;
use crate::outline_offset::offset_outline;
use crate::{Error, ErrorCode, Result};

/// How much wider a stem is three hundred weight units up. A Bold (700)
/// stem is about one and a half times a Regular's (400). Each step of three
/// hundred multiplies by the same factor. So a Black (900) stem is about
/// twice a Regular's, and a Light (300) stem six sevenths of one.
pub const STEP_OF_300: f64 = 1.55;

/// The smallest fraction of the weight gain that a glyph takes, however
/// narrow its counters. A letter whose counters are small by design still
/// looks like the heavier style.
pub const LEAST_SHARE: f64 = 0.5;

/// The weight names that people use, as the OS/2 weight class defines them.
/// Longer names come first, so that `ExtraBold` is not read as `Bold`.
const WEIGHT_WORDS: [(&str, u16); 18] = [
    ("extralight", 200),
    ("ultralight", 200),
    ("extrabold", 800),
    ("ultrabold", 800),
    ("semibold", 600),
    ("demibold", 600),
    ("hairline", 100),
    ("regular", 400),
    ("normal", 400),
    ("medium", 500),
    ("black", 900),
    ("heavy", 900),
    ("thin", 100),
    ("light", 300),
    ("book", 400),
    ("roman", 400),
    ("bold", 700),
    ("plain", 400),
];

/// The weight that a style name gives: Bold is 700, Light 300, ExtraBold
/// 800. A name with no weight word in it (Regular, Italic, Wide) is 400.
pub fn weight_of_name(name: &str) -> u16 {
    let name = name.to_ascii_lowercase().replace([' ', '-', '_'], "");
    WEIGHT_WORDS
        .iter()
        .find(|(word, _)| name.contains(word))
        .map_or(400, |(_, class)| *class)
}

/// A weight as people write it: a number from 1 to 1000, or a weight word
/// (thin, light, regular, medium, semibold, bold, extrabold, black).
pub fn parse_weight(text: &str) -> Result<u16> {
    let text = text.trim();
    if let Ok(n) = text.parse::<f64>() {
        if n.is_finite() && (1.0..=1000.0).contains(&n) {
            return Ok(n.round() as u16);
        }
        return Err(Error::new(
            ErrorCode::Validation,
            format!("a weight is between 1 and 1000, not {text}"),
        )
        .with_hint("Bold is 700, Regular 400, Light 300."));
    }
    let word = text.to_ascii_lowercase().replace([' ', '-', '_'], "");
    WEIGHT_WORDS
        .iter()
        .find(|(w, _)| *w == word)
        .map(|(_, class)| *class)
        .ok_or_else(|| {
            Error::new(
                ErrorCode::Validation,
                format!("`{text}` is not a weight"),
            )
            .with_hint(
                "Use a number from 1 to 1000, or thin, light, regular, medium, semibold, bold, extrabold or black.",
            )
        })
}

/// How much the pen widens from weight `from` to weight `to`.
pub fn pen_scale(from: u16, to: u16) -> f64 {
    STEP_OF_300.powf((f64::from(to) - f64::from(from)) / 300.0)
}

/// A glyph whose stems grew less than the rest, so its counters stay open.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HeldBack {
    pub glyph: String,
    /// The fraction of the weight gain that it took, from [`LEAST_SHARE`]
    /// to 1.
    pub share: f64,
    /// The pen scale that it is drawn with while it follows the style's new
    /// pen (its `pen_scale`), so that it stays in step when the pen changes.
    pub pen_scale: f64,
    /// The width of the pen that it is now drawn with.
    pub pen_width: f64,
}

/// A glyph that no pen draws, with its outline grown (or thinned) by
/// `distance`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offset {
    pub glyph: String,
    pub distance: f64,
}

/// What drawing a style at another weight changes, and the one op that
/// changes it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WeightChange {
    pub from: u16,
    pub to: u16,
    /// The font pen's width before and after.
    pub pen_width: (f64, f64),
    pub held_back: Vec<HeldBack>,
    pub offset: Vec<Offset>,
    /// How many glyphs were spaced again.
    pub respaced: usize,
    /// Why the spacing was left as it was, when it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing_kept: Option<String>,
    /// All of it, as one undo step.
    #[serde(skip)]
    pub op: Op,
}

fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// A fraction rounded to three decimals: a thousandth of a pen is less than
/// a unit.
fn tidy_share(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Draw `font`, which is at weight `from`, at weight `to`. The result is one
/// op that does four things:
///
/// - widens the pens, and in a heavier style narrows strokes where they crowd;
/// - holds back the stems of glyphs whose counters cannot take the full gain;
/// - grows the outlines that no pen draws;
/// - spaces every glyph again.
///
/// A placeholder keeps the pen that the template gave it, widened by the
/// same step as its style's pen, and stays a placeholder.
pub fn at_weight(font: &Font, from: u16, to: u16) -> Result<WeightChange> {
    for w in [from, to] {
        if !(1..=1000).contains(&w) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("a weight is between 1 and 1000, not {w}"),
            ));
        }
    }
    if from == to {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("the style is already at weight {to}"),
        )
        .with_hint("Choose another weight, such as bold (700) or light (300)."));
    }
    let scale = pen_scale(from, to);
    let mut ops = Vec::new();
    // The skeletons were drawn for the lighter pen. So a heavier style narrows
    // its strokes where they crowd, and keeps the white between them open.
    let heavier = scale > 1.0;
    let mut style = font.style.clone();
    style.pen.width = tidy(style.pen.width * scale);
    style.rules.narrow_where_crowded |= heavier;
    let pen_width = (font.style.pen.width, style.pen.width);
    ops.push(Op::SetStyle { style });
    for (script, s) in &font.script_styles {
        let mut s = s.clone();
        s.pen.width = tidy(s.pen.width * scale);
        s.rules.narrow_where_crowded |= heavier;
        ops.push(Op::SetScriptStyle {
            script: script.clone(),
            style: Some(s),
        });
    }

    let references = References::of(font)?;
    let mut held_back = Vec::new();
    let mut offset = Vec::new();
    for g in font.ordered_glyphs() {
        if g.status == GlyphStatus::Placeholder {
            if let Some(placeholder) = placeholder_at_weight(font, g, scale) {
                ops.push(Op::RestoreGlyph { glyph: placeholder });
            }
            continue;
        }
        let pen = font.pen_of(g);
        let gain = pen.width * (scale - 1.0);
        // A monospace m or w takes the whole gain. Its drawing thins the
        // inner stems and spreads the outer ones where they crowd (see
        // `crowded_stems`), so its edges stay as heavy as the n's edges.
        let share = if gain > 0.0 && !crate::crowded_stems::relieves_itself(font, g)? {
            references.share(font, g)?
        } else {
            1.0
        };
        if g.baked {
            if g.outline.is_empty() {
                continue;
            }
            let stem_scale = font.style_of(g).rules.stem_scale;
            let distance = tidy(gain * share * stem_scale / 2.0);
            if distance == 0.0 {
                continue;
            }
            let grown = offset_outline(&g.outline, distance)?;
            let outline = keep_on_lines(font, &g.outline, grown, distance)?;
            // The grown outline is computed, not drawn. It is snapped to the
            // outline grid, where the expander would have put it. So the new
            // style's files hold the same outline as a full save of the
            // drawn font would.
            let outline = outline
                .into_iter()
                .map(|c| match c.path.to_bezpath() {
                    Ok(path) => Contour {
                        path: SvgPath::from_bezpath(&crate::stored_outline::grid_path(&path)),
                    },
                    Err(_) => c,
                })
                .collect();
            ops.push(Op::SetOutline {
                glyph: g.name.clone(),
                outline,
            });
            offset.push(Offset {
                glyph: g.name.clone(),
                distance,
            });
        } else if !g.strokes.is_empty() {
            // The glyph's own step: the whole scale where its counters can
            // take the whole gain, and less where they cannot.
            let step = 1.0 + (scale - 1.0) * share;
            let had = g.pen_scale.unwrap_or(1.0);
            let pen_scale = tidy_share(had * step / scale);
            if (pen_scale - had).abs() > 1e-9 {
                ops.push(Op::SetPenScale {
                    glyph: g.name.clone(),
                    scale: Some(pen_scale),
                    // A most set for one weight is still a most at another.
                    at_most: g.pen_scale_at_most,
                });
            }
            let pen_width = match &g.pen {
                Some(own) => {
                    let mut own = own.clone();
                    own.width = tidy(own.width * step);
                    let width = own.width;
                    ops.push(Op::SetGlyphPen {
                        glyph: g.name.clone(),
                        pen: Some(own),
                    });
                    width
                }
                None => tidy(tidy(font.style_of(g).pen.width * scale) * pen_scale),
            };
            if share < 1.0 {
                held_back.push(HeldBack {
                    glyph: g.name.clone(),
                    share: (share * 100.0).round() / 100.0,
                    pen_scale,
                    pen_width,
                });
            }
        }
    }

    let mut respaced = 0;
    let spacing_kept = if let Some(advance) = font.monospace {
        Some(format!(
            "the font is monospace: every glyph keeps its advance of {advance}"
        ))
    } else {
        // The white between letters keeps step with the white inside them.
        // Every sidebearing, whether set by hand or not, changes as the n's
        // counter changes (the H's, for a capital).
        let after = references.drawn_with(font, &ops)?;
        let step =
            |before: &Option<(String, f64)>, after: &Option<(String, f64)>| match (before, after) {
                (Some((_, b)), Some((_, a))) if *b > 0.0 && *a > 0.0 => Some(a / b),
                _ => None,
            };
        let lower = step(&references.lower, &after.lower);
        let upper = step(&references.upper, &after.upper);
        // Parts come first, so that a glyph built from a part is spaced
        // where the part ends up.
        for g in crate::parts::parts_first(font, font.ordered_glyphs().collect()) {
            // Placeholders never move; marks and accented letters are not
            // spaced on their own (see `sidebearings_for`). A full-width
            // glyph (an ideograph, a kana, a mark of Han text) keeps the em
            // for its advance at every weight.
            if g.status == GlyphStatus::Placeholder
                || font.full_width(g)
                || g.is_mark()
                || g.name.starts_with(crate::model::MARK_PREFIX)
                || crate::mark_seating::seated_advance(font, g).is_some()
            {
                continue;
            }
            let k = if is_lowercase(font, g)? {
                lower.or(upper)
            } else {
                upper.or(lower)
            }
            .unwrap_or(1.0);
            // A letter that is drawn to join by its body, with its joins
            // stretched.
            let Some(had) = crate::spacing::sidebearings_of(font, g)? else {
                continue;
            };
            ops.push(Op::SetSidebearings {
                glyph: g.name.clone(),
                left: Some((had.0 * k).round()),
                right: Some((had.1 * k).round()),
            });
            respaced += 1;
        }
        None
    };

    Ok(WeightChange {
        from,
        to,
        pen_width,
        held_back,
        offset,
        respaced,
        spacing_kept,
        op: Op::Batch {
            label: Some(format!("draw at weight {to}")),
            ops,
        },
    })
}

/// The placeholder `glyph` with its own pen at the new weight, or `None` when
/// it has no pen of its own. The template gives a placeholder a copy of its
/// style's pen, so that a later change of that pen leaves the placeholder as
/// the template drew it. A style drawn at another weight must still draw its
/// placeholders at that weight. So the copy is widened by the step of the
/// style's pen, as `family::pen_in_style` widens a pen that an edit carries
/// to another style.
fn placeholder_at_weight(font: &Font, glyph: &Glyph, scale: f64) -> Option<Glyph> {
    let own = glyph.pen.as_ref()?;
    if glyph.baked {
        return None;
    }
    let style = &font.style_of(glyph).pen;
    let was = glyph.share_of(style).width;
    let mut wider = style.clone();
    wider.width = tidy(style.width * scale);
    let now = glyph.share_of(&wider).width;
    if was <= 0.0 || now <= 0.0 {
        return None;
    }
    let mut pen = own.clone();
    pen.width = tidy(own.width * now / was);
    if pen == *own {
        return None;
    }
    let mut placeholder = Glyph {
        pen: Some(pen),
        ..glyph.clone()
    };
    // The session draws an empty outline once the whole change has applied:
    // with the style's new pen and rules, and all such glyphs side by side.
    // Undo puts the old outline back as it was.
    if crate::ops::outline_is_derived(&placeholder) {
        placeholder.outline.clear();
    }
    Some(placeholder)
}

/// The counters that the other glyphs are compared with: the n's for a
/// lowercase letter and the H's for a capital. Each one falls back on the
/// other. Each entry holds the glyph's name and its counter.
struct References {
    lower: Option<(String, f64)>,
    upper: Option<(String, f64)>,
}

impl References {
    fn of(font: &Font) -> Result<Self> {
        let first = |chars: &[char]| -> Result<Option<(String, f64)>> {
            for c in chars {
                if let Some(g) = font.ordered_glyphs().find(|g| g.unicodes.contains(c))
                    && let Some(w) = narrowest_counter(font, g)?
                {
                    return Ok(Some((g.name.clone(), w)));
                }
            }
            Ok(None)
        };
        Ok(References {
            lower: first(&['n', 'н', 'o', 'о'])?,
            upper: first(&['H', 'Н', 'O', 'О'])?,
        })
    }

    /// The same glyphs' counters once `ops` have drawn the font at its new
    /// weight. Only they are drawn again, not the whole font.
    fn drawn_with(&self, font: &Font, ops: &[Op]) -> Result<Self> {
        let mut probe = font.clone();
        let names: Vec<&str> = [&self.lower, &self.upper]
            .into_iter()
            .flatten()
            .map(|(name, _)| name.as_str())
            .collect();
        for op in ops {
            match op {
                Op::SetStyle { style } => probe.style = style.clone(),
                Op::SetScriptStyle {
                    script,
                    style: Some(style),
                } => {
                    probe.script_styles.insert(script.clone(), style.clone());
                }
                Op::SetGlyphPen { glyph, pen } if names.contains(&glyph.as_str()) => {
                    probe.glyph_mut(glyph)?.pen = pen.clone();
                }
                Op::SetPenScale {
                    glyph,
                    scale,
                    at_most,
                } if names.contains(&glyph.as_str()) => {
                    let g = probe.glyph_mut(glyph)?;
                    g.pen_scale = *scale;
                    g.pen_scale_at_most = *at_most;
                }
                Op::SetOutline { glyph, outline } if names.contains(&glyph.as_str()) => {
                    probe.glyph_mut(glyph)?.outline = outline.clone();
                }
                Op::RestoreGlyph { glyph } if names.contains(&glyph.name.as_str()) => {
                    *probe.glyph_mut(&glyph.name)? = glyph.clone();
                }
                _ => {}
            }
        }
        let measure = |reference: &Option<(String, f64)>| -> Result<Option<(String, f64)>> {
            let Some((name, _)) = reference else {
                return Ok(None);
            };
            let mut glyph = probe.glyph(name)?.clone();
            if !glyph.baked {
                glyph.outline = crate::expand::expand_named(
                    &probe,
                    name,
                    &crate::expand::ExpandOptions::default(),
                )?;
            }
            Ok(narrowest_counter(&probe, &glyph)?.map(|w| (name.clone(), w)))
        };
        Ok(References {
            lower: measure(&self.lower)?,
            upper: measure(&self.upper)?,
        })
    }

    /// The fraction of the weight gain that `glyph`'s counters can take.
    fn share(&self, font: &Font, glyph: &Glyph) -> Result<f64> {
        let lower = is_lowercase(font, glyph)?;
        let reference = if lower {
            self.lower.as_ref().or(self.upper.as_ref())
        } else {
            self.upper.as_ref().or(self.lower.as_ref())
        };
        let (Some((_, reference)), Some(own)) = (reference, narrowest_counter(font, glyph)?) else {
            return Ok(1.0);
        };
        if *reference <= 0.0 {
            return Ok(1.0);
        }
        Ok((own / reference).clamp(LEAST_SHARE, 1.0))
    }
}

fn outline_of(glyph: &Glyph) -> Result<BezPath> {
    let mut all = BezPath::new();
    for c in &glyph.outline {
        all.extend(c.path.to_bezpath()?);
    }
    Ok(all)
}

/// Whether a glyph is set between the baseline and the x-height. The
/// function decides by the glyph's letter when it has one, and otherwise by
/// where its ink reaches.
fn is_lowercase(font: &Font, glyph: &Glyph) -> Result<bool> {
    if let Some(c) = glyph.unicodes.iter().find(|c| c.is_alphabetic()) {
        return Ok(c.is_lowercase());
    }
    let path = outline_of(glyph)?;
    if path.elements().is_empty() {
        return Ok(false);
    }
    let top = path.bounding_box().y1;
    Ok(top <= font.metrics.x_height + font.style.rules.overshoot + 1.0)
}

/// The white between a glyph's stems. On each of five lines across the
/// middle of its zone, the function finds the narrowest gap between two
/// runs of ink, and returns the widest of those. A letter with stems side
/// by side (m, ш) is narrow on every line. A letter that opens out (v, k,
/// A) is narrow only near its crotch, and a crotch belongs to the join,
/// not to the stems. A small sign that stands outside the middle of the
/// zone (a mark, a quote) is measured across its own height. `None` for a
/// glyph whose ink is one run across (l, r, a dot).
fn narrowest_counter(font: &Font, glyph: &Glyph) -> Result<Option<f64>> {
    let path = outline_of(glyph)?;
    if path.elements().is_empty() {
        return Ok(None);
    }
    let bbox = path.bounding_box();
    let top = if is_lowercase(font, glyph)? {
        font.metrics.x_height
    } else {
        font.metrics.cap_height
    };
    let (mut low, mut high) = (bbox.y0.max(0.0), bbox.y1.min(top));
    if high - low < 0.3 * top {
        (low, high) = (bbox.y0, bbox.y1);
    }
    // Each piece of ink is measured on its own. The white between the two
    // dots of a dieresis, or between two quotes, is not a counter that their
    // strokes can clog.
    let pieces: Vec<BezPath> = flatten_rings(&path, 0.5)
        .simplify_shape(FillRule::NonZero)
        .iter()
        .map(|piece: &Polygon| {
            let mut ring_path = BezPath::new();
            for ring in piece {
                for (i, p) in ring.iter().enumerate() {
                    if i == 0 {
                        ring_path.move_to((p[0], p[1]));
                    } else {
                        ring_path.line_to((p[0], p[1]));
                    }
                }
                ring_path.close_path();
            }
            ring_path
        })
        .collect();
    Ok([0.3, 0.4, 0.5, 0.6, 0.7]
        .iter()
        .map(|f| low + (high - low) * f)
        .filter_map(|y| {
            pieces
                .iter()
                .flat_map(|piece| {
                    ink_runs_at_y(piece, y)
                        .windows(2)
                        .map(|w| w[1].0 - w[0].1)
                        .collect::<Vec<_>>()
                })
                .filter(|gap| *gap > 0.0)
                .reduce(f64::min)
        })
        .reduce(f64::max))
}

/// Put the grown outline back on the font lines that the old outline stood
/// on. An edge that sat on the baseline, the x-height, the cap height, the
/// ascender or the descender (within the overshoot) stays there. The growth
/// that this edge would have taken goes to the free edge instead. When both
/// edges sit on lines, the drawing is fitted between them.
fn keep_on_lines(
    font: &Font,
    before: &[Contour],
    after: Vec<Contour>,
    distance: f64,
) -> Result<Vec<Contour>> {
    let bbox = |contours: &[Contour]| -> Result<Option<kurbo::Rect>> {
        let mut all = BezPath::new();
        for c in contours {
            all.extend(c.path.to_bezpath()?);
        }
        Ok((!all.elements().is_empty()).then(|| all.bounding_box()))
    };
    let (Some(old), Some(new)) = (bbox(before)?, bbox(&after)?) else {
        return Ok(after);
    };
    let m = &font.metrics;
    let lines = [0.0, m.x_height, m.cap_height, m.ascender, m.descender];
    let reach = font.style.rules.overshoot_most() + 1.0;
    let on_line = |y: f64| lines.iter().any(|l| (y - l).abs() <= reach);
    let (bottom, top) = match (on_line(old.y0), on_line(old.y1)) {
        (true, true) => (old.y0, old.y1),
        (true, false) => (old.y0, old.y1 + 2.0 * distance),
        (false, true) => (old.y0 - 2.0 * distance, old.y1),
        (false, false) => return Ok(after),
    };
    if new.height() <= 0.0 || top <= bottom {
        return Ok(after);
    }
    let k = (top - bottom) / new.height();
    let map = Affine::translate((0.0, bottom))
        * Affine::scale_non_uniform(1.0, k)
        * Affine::translate((0.0, -new.y0));
    after
        .into_iter()
        .map(|c| {
            Ok(Contour {
                path: SvgPath::from_bezpath(&(map * c.path.to_bezpath()?)),
            })
        })
        .collect()
}
