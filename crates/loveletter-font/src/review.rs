//! The remarks that a designer would make about a glyph. The review takes them from
//! measurements instead of pixels, and gives each remark the command that fixes it.
//! An agent that can only run the CLI uses this list to check its own work. A person
//! sees the same list in the editor.

use kurbo::{Affine, BezPath, ParamCurve, PathEl, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::measure::{ink_runs_at_y, measure_glyph};
use crate::model::{Font, Glyph, GlyphStatus, HalfForm, Position, SvgPath, Terminal};
use crate::spacing::sidebearings_for;
use crate::variation::master_font;
use crate::{Error, ErrorCode, Result};

/// The version of what the review checks. A change that can change the
/// findings of an unchanged font moves it, so that a review remembered by an
/// older build is made again (see `loveletter_compile::score_cache`).
/// 1: a part is also drawn as its users with the lightest and the heaviest
/// pen draw it (`_where_used`).
/// 2: those two users are chosen among the frequent characters, and the
/// finding counts the users that show the fault in their own review; a part
/// squeezed on the left where the font draws its left form is named too.
/// 3: a font that chose one pen for its ideographs (`font weight-policy
/// one-pen`) gets no `too_dense` or `too_light` remark, and its crowded
/// ideographs are not sent to `font even`.
/// 4: a stroke drawn below `expand::NARROWEST` of its pen along a stretch
/// is named (`stroke_thinned`).
/// 5: under one pen, an ideograph drawn with a stored pen scale or a pen of
/// its own is reported (`off_one_pen`), and a crowded one is sent to a most
/// (`--at-most`), which choosing one pen keeps.
/// 6: a part that the glyph's own strokes draw again is named
/// (`drawn_twice`).
pub const REVIEW_RULES: u32 = 6;

/// How far ink may stop short of a joining edge before the review counts a gap.
/// The outline is refitted to a quarter unit, so a difference of one unit comes from
/// the measurement, not from the drawing.
const JOIN_SLACK: f64 = 1.0;

/// How much a finding matters. `High` breaks a build or a letter, `Medium`
/// is visible in text, and `Low` is polish.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    High,
    Medium,
    Low,
}

impl Severity {
    /// The word that a person reads: `high`, `medium`, `low`.
    pub fn word(self) -> &'static str {
        match self {
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Finding {
    /// A stable name for the kind of remark, for agents.
    pub code: String,
    pub severity: Severity,
    /// The remark in the words of a designer, with the numbers.
    pub message: String,
    /// The `loveletter` command that fixes it.
    pub fix: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GlyphReview {
    pub glyph: String,
    pub findings: Vec<Finding>,
}

fn finding(code: &str, severity: Severity, message: String, fix: String) -> Finding {
    Finding {
        code: code.into(),
        severity,
        message,
        fix,
    }
}

fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Every finding about one glyph, worst first.
pub fn review_glyph(font: &Font, glyph: &Glyph) -> Result<Vec<Finding>> {
    let [review] = <[GlyphReview; 1]>::try_from(review_glyphs(font, &[glyph])?).map_err(|_| {
        Error::new(
            ErrorCode::Internal,
            format!("the review of `{}` came back empty", glyph.name),
        )
    })?;
    Ok(review.findings)
}

/// Every finding about each of `glyphs`, worst first, in the order given.
/// What the glyphs are measured against (the font's letters, its Han set,
/// the hand pairs that collide) is measured once for all of them.
pub fn review_glyphs(font: &Font, glyphs: &[&Glyph]) -> Result<Vec<GlyphReview>> {
    // Measured in the frame that the letters were drawn in (see `Font::upright`).
    let glyphs: Vec<std::borrow::Cow<'_, Glyph>> =
        glyphs.iter().map(|g| font.upright_glyph(g)).collect();
    let names: Vec<&str> = glyphs.iter().map(|g| g.name.as_str()).collect();
    let upright = crate::timing::timed("review: stand the font upright", || font.upright());
    let font: &Font = &upright;
    // The review finds out once whether the font joins at the middle. It does not
    // ask again for each joined letter that the font-wide measures visit (see
    // `with_mid_known`).
    crate::cursive::with_mid_known(font, || {
        let measured = Measured {
            context: Some(crate::timing::timed(
                "review: what the font's letters share",
                || crate::consistency::Context::of(font),
            )?),
            han: crate::han_evenness::HanSet::for_reviews(font, &names)?,
            letters: Some(crate::timing::timed("review: letter sets", || {
                crate::letter_colour::LetterSets::of(font)
            })?),
            parts: std::sync::OnceLock::new(),
        };
        // A part drawn as the glyphs that place it draw it.
        let where_used = crate::timing::timed("review: parts where they are used", || {
            crate::part_in_users::WhereUsed::of_glyphs(font, &names)
        })?;
        // A hand pair on either side of a glyph whose ink collides in this style.
        let collisions = crate::timing::timed("review: hand pairs that collide", || {
            collision_findings(font)
        })?;
        let mut reviews = Vec::with_capacity(glyphs.len());
        for glyph in &glyphs {
            let mut out = crate::timing::timed("review: the glyph", || {
                review_glyph_in(font, glyph, &measured, &mut Vec::new())
            })?;
            out.extend(where_used.of_part(&glyph.name).iter().cloned());
            for (pair, f) in &collisions {
                if pair.contains(&glyph.name) {
                    out.push(f.clone());
                }
            }
            out.sort_by_key(|f| f.severity);
            reviews.push(GlyphReview {
                glyph: glyph.name.clone(),
                findings: out,
            });
        }
        Ok(reviews)
    })
}

/// How much taller than wide a whole part may be scaled on the left of a
/// character before it reads as squeezed: the composer's own threshold for
/// asking for a form (see `han_structure`).
const SQUEEZED_ON_THE_LEFT: f64 = 1.25;

/// A whole part placed on the left of a character and scaled much narrower
/// than tall. The composer caps that squeeze, so the part sits short in the
/// middle of the height (彳 in 彼, 身 in 射). The fix depends on what the
/// font has:
/// - no left form of the part: the fix draws one (`glyph draw-left-form`),
///   and every character with the part on its left is composed again;
/// - a left form already: the character was laid out without it. The
///   template places 将 by hand, and a character composed before the form
///   came keeps the whole part. The fix composes the character again from
///   its structure: the one that it keeps, else the one that its placed
///   parts show (see [`compose_with_form`]).
fn squeezed_left_parts(font: &Font, glyph: &Glyph) -> Vec<Finding> {
    let em = f64::from(font.metrics.upm);
    let mut out = Vec::new();
    for (index, component) in glyph.components.iter().enumerate() {
        let [sx, _, _, sy, dx, _] = component.transform;
        if sx <= 0.0 || sy <= 0.0 || sy / sx <= SQUEEZED_ON_THE_LEFT {
            continue;
        }
        let Some(base) = font.glyphs.get(&component.base) else {
            continue;
        };
        if base.position_form.is_some() || dx + sx * base.advance / 2.0 > em * 0.45 {
            continue;
        }
        let Some(c) = base.unicodes.first().copied() else {
            continue;
        };
        let Ok(chosen) = crate::han_structure::choose(font, c, Position::Left) else {
            continue;
        };
        if chosen.squeezed {
            out.push(finding(
                "part_squeezed_on_left",
                Severity::Medium,
                format!(
                    "{c} stands on the left squeezed to {} × {} for want of a left form, so it sits short",
                    tidy(sx),
                    tidy(sy)
                ),
                format!("glyph draw-left-form {c}"),
            ));
        } else if chosen.glyph != base.name
            && let Some(fix) = compose_with_form(font, glyph, index, c, &chosen.glyph)
        {
            out.push(finding(
                "part_squeezed_on_left",
                Severity::Medium,
                format!(
                    "{c} stands whole on the left, squeezed to {} × {}, though the font draws its left form `{}`",
                    tidy(sx),
                    tidy(sy),
                    chosen.glyph
                ),
                fix,
            ));
        }
    }
    out
}

/// The command that lays `glyph` out again so that its component `index`,
/// the whole part `c`, gives way to the part's left form `form`. The
/// composer takes a left form for a part on the left of ⿰ or ⿲:
/// - a character that keeps its structure is composed again from it;
/// - a character placed by hand is composed from the structure that its
///   placed parts show (⿰丬⿱夕寸 for 将), redrawn when it is drawn by hand.
///
/// Where the part stands anywhere else (册 under 口 in 嗣), or the
/// character shows no structure (it draws strokes of its own beside the
/// part, as the template's 接 does), the composer takes no left form, and
/// the fix places the form by hand. `None` for a part inside another (古
/// inside 尸 in 剧, 幺 inside 山 in 幽), where a left form has no place, and
/// where the structure is the one that the tool ships and means the part
/// whole.
fn compose_with_form(
    font: &Font,
    glyph: &Glyph,
    index: usize,
    c: char,
    form: &str,
) -> Option<String> {
    let name = &glyph.name;
    let base = &glyph.components[index].base;
    let by_hand = format!(
        "glyph set-components {name} with `{form}` in place of `{base}`, placed by hand (the composer takes a left form only for a part on the left of ⿰ or ⿲)"
    );
    let (text, slot, kept) = match glyph.structure.as_deref() {
        Some(text) if crate::hangul::parse_structure(text).is_none() => {
            let slot = crate::part_ink::slots(font, glyph)
                .get(index)
                .copied()
                .flatten()
                .map(|(_, slot)| slot);
            (text.to_owned(), slot, true)
        }
        _ => {
            let Some(parts) = crate::placed_structure::parts(font, glyph) else {
                return Some(by_hand);
            };
            if parts.inside_another(index) {
                return None;
            }
            match parts.structure() {
                Some(placed) => (placed.text, placed.slots.get(index).copied(), false),
                None => return Some(by_hand),
            }
        }
    };
    match slot {
        Some(Position::Left) => {}
        Some(Position::Inner) => return None,
        _ => return Some(by_hand),
    }
    // The structure that the tool ships for a character writes a form
    // wherever it means one, so a base that it writes is meant whole there
    // (see `han_structure::choose_for`).
    let written: String = text.split_whitespace().collect();
    let shipped = glyph
        .unicodes
        .first()
        .and_then(|ch| crate::han_ids::structure(*ch))
        .is_some_and(|s| s.split_whitespace().collect::<String>() == written);
    let takes = crate::han_structure::choose_for(font, c, Position::Left, shipped)
        .is_ok_and(|chosen| !chosen.squeezed && chosen.glyph == form);
    if !takes {
        return None;
    }
    Some(if kept {
        format!("glyph compose {name}")
    } else if crate::han_compose::drawn_by_hand(glyph) {
        format!("glyph compose {name} --ids {written} --redraw")
    } else {
        format!("glyph compose {name} --ids {written}")
    })
}

/// A hand pair that is kerned tighter than the ink of this style allows, as a finding
/// with the two glyphs that collide. A style that was copied from another keeps its
/// hand pairs (see `kern_collisions`).
fn collision_findings(font: &Font) -> Result<Vec<([String; 2], Finding)>> {
    Ok(crate::kern_collisions::hand_collisions(font)?
        .into_iter()
        .map(|c| {
            let f = finding(
                "hand_kern_collides",
                Severity::Medium,
                crate::kern_collisions::collision_said(&c),
                c.fix.clone(),
            );
            (c.glyphs, f)
        })
        .collect())
}

/// What the review of each glyph is measured against. The review measures
/// it once for all the glyphs that it reviews.
struct Measured<'a> {
    /// What the font's Latin letters share. A whole-font review that
    /// reviews no letter again does not measure it.
    context: Option<crate::consistency::Context>,
    /// The Han set that an ideograph is compared with.
    han: crate::han_evenness::HanSet,
    /// The sets of letters that a letter's colour is compared with, as
    /// `context` is measured.
    letters: Option<crate::letter_colour::LetterSets>,
    /// The glyphs that other glyphs place as parts, read the first time
    /// that the review of a glyph asks (see [`Measured::parts`]).
    parts: std::sync::OnceLock<std::collections::BTreeSet<&'a str>>,
}

/// The error for a letter reviewed without the measures of the letters.
fn letters_unmeasured() -> Error {
    Error::new(
        ErrorCode::Internal,
        "a letter was reviewed without the measures of the font's letters",
    )
}

impl<'a> Measured<'a> {
    /// What the font's Latin letters share.
    fn context(&self) -> Result<&crate::consistency::Context> {
        self.context.as_ref().ok_or_else(letters_unmeasured)
    }

    /// The sets of letters that a letter's colour is compared with.
    fn letters(&self) -> Result<&crate::letter_colour::LetterSets> {
        self.letters.as_ref().ok_or_else(letters_unmeasured)
    }

    /// The glyphs of `font` that other glyphs place as parts. Only the
    /// review of a Han character asks, so the review of a Latin letter
    /// does not read every glyph for it.
    fn parts(&self, font: &'a Font) -> &std::collections::BTreeSet<&'a str> {
        self.parts
            .get_or_init(|| crate::han_balance::parts_in_use(font))
    }
}

/// The review of one glyph against measurements of the whole font, taken once.
///
/// `spots` takes what the outline checks found and the points that each was
/// read at, for the review of the parts that the glyph places.
fn review_glyph_in<'a>(
    font: &'a Font,
    glyph: &Glyph,
    measured: &Measured<'a>,
    spots: &mut Vec<crate::part_in_users::Spot>,
) -> Result<Vec<Finding>> {
    let name = &glyph.name;
    let mut out = Vec::new();

    // Not drawn yet, or never accepted. A space (the ideographic one too)
    // is meant to be empty.
    let space = name == "space"
        || (!glyph.unicodes.is_empty() && glyph.unicodes.iter().all(|c| c.is_whitespace()));
    if glyph.strokes.is_empty() && glyph.outline.is_empty() {
        if !space && glyph.advance > 0.0 {
            out.push(finding(
                "no_drawing",
                Severity::Medium,
                "has no strokes and no outline".into(),
                format!("glyph set-skeleton {name} --strokes '<json>'"),
            ));
        }
        return Ok(out);
    }
    if glyph.status == GlyphStatus::Placeholder {
        out.push(finding(
            "placeholder",
            Severity::Low,
            "still the template's placeholder, not accepted into the font".into(),
            format!("glyph derive {name}"),
        ));
    }
    if glyph.outline.is_empty() {
        return Ok(out);
    }
    // A part that the glyph's own strokes draw again: the glyph comes out
    // heavier, as a blob.
    for twice in crate::drawn_twice::parts_drawn_twice(font, glyph)? {
        out.push(finding(
            "drawn_twice",
            Severity::High,
            format!(
                "draws `{}` twice: its own strokes cover {:.0}% of that part's ink",
                twice.part,
                twice.covered * 100.0
            ),
            format!("glyph set-components {name} --components none"),
        ));
    }
    // An outline override that moves nothing, or that bends the outline badly.
    out.extend(crate::outline_overrides::findings(font, glyph));
    // A stroke drawn much thinner than its pen, along a stretch: it looks
    // lighter than the rest of the glyph.
    out.extend(crate::stroke_width::findings(font, glyph)?);
    // The review measures an ideograph or a mark of Han text as Han: on the em, by
    // its own outline. The Latin remarks do not apply to it. Those remarks cover a
    // stem against the pen (measured on the x-height), terminals and feet against
    // the font's rule, a spacing rule, marks and siblings.
    if font.full_width(glyph) {
        out.extend(han_findings(font, glyph, measured, spots)?);
        out.extend(squeezed_left_parts(font, glyph));
        out.sort_by_key(|f| f.severity);
        return Ok(out);
    }
    // A letter beside the rest of its set: a grey far from the set's, or a
    // spot where its strokes clot (see `letter_colour`).
    out.extend(crate::letter_colour::findings(
        font,
        glyph,
        measured.letters()?,
    )?);

    // Tabular figures that are kerned: running text looks even, but a column of
    // figures that holds a kerned pair shifts by its kern. The review reports this
    // once, on the first figure in such a pair.
    if let Some((pairs, left, right, value)) = crate::spacing::tabular_figures_kerned(font, glyph) {
        out.push(finding(
            "tabular_figures_kerned",
            Severity::Low,
            format!(
                "the figures share one width for tables, and {pairs} pairs of them are kerned (`{left}`·`{right}` by {}): a column of figures that holds one of those pairs shifts by its kern",
                tidy(value)
            ),
            format!(
                "kern delete {left} {right} keeps the columns where tables matter more than text; tabular figures of their own (`{left}.tf`), never kerned, keep both"
            ),
        ));
    }

    // Weight: the narrowest true stem against the pen. Only a letter or a
    // figure that is drawn with an upright stem has one. A scan through crossing
    // diagonals (X, Х, Z), a drop, a quote or a math sign measures a width that
    // is no stem at all.
    let pen = font.pen_of(glyph).width;
    let measure = measure_glyph(font, glyph)?;
    // Only a run that an upright stroke of the skeleton passes through is a
    // stem. Where the scan cuts the curved side of a bowl (b d p q) or the leg of a
    // diagonal (Y), it measures more than the pen width, and these are not stems
    // that differ from the pen.
    // In a style that narrows where strokes crowd, a stem that runs beside
    // another stroke is drawn thinner on purpose (see
    // `expand::craft::crowded_scales` and `relieved_profile`), so only a stem
    // with a pen of white on either side is measured against the pen.
    let narrows = font.style_of(glyph).rules.narrow_where_crowded;
    let runs = upright_runs(font, glyph, measure.scan_y)?;
    let all = ink_runs_at_y(&outline_path(glyph)?, measure.scan_y);
    let beside_another = |run: &(f64, f64)| {
        all.iter()
            .any(|other| other != run && (other.0 - run.1).max(run.0 - other.1) < pen)
    };
    let stem = runs
        .iter()
        .filter(|run| !(narrows && beside_another(run)))
        .map(|(a, b)| b - a)
        .filter(|w| *w >= pen * 0.5 && *w <= pen * 2.0)
        .reduce(f64::min)
        .filter(|_| has_upright_stem(font, glyph));
    if let Some(stem) = stem
        && (stem - pen).abs() > pen * 0.1
    {
        out.push(finding(
            "stem_off_pen",
            Severity::Medium,
            format!(
                "vertical stem reads {} while the pen is {}",
                tidy(stem),
                tidy(pen)
            ),
            if glyph.pen.is_some() {
                format!(
                    "glyph set-pen {name} --pen '{{\"shape\":\"ellipse\",\"width\":{}}}'",
                    tidy(pen)
                )
            } else {
                "font set-style --pen '<json>' (or glyph set-pen for this glyph alone)".into()
            },
        ));
    }

    // Counters at the masters: a bowl that closes when the pen grows cannot
    // interpolate, and it looks like a blot before that.
    if !glyph.strokes.is_empty() && !glyph.baked {
        let default_contours = glyph.outline.len();
        for master in &font.masters {
            let drawn = master_font(font, master)?;
            let Ok(as_master) = drawn.glyph(name) else {
                continue;
            };
            let contours = as_master.outline.len();
            if contours < default_contours {
                out.push(finding(
                    "counter_closes_at_master",
                    Severity::High,
                    format!(
                        "a counter closes at the {} master ({contours} contours against {default_contours})",
                        master.name
                    ),
                    format!(
                        "font set-master --name {} with a lighter pen, or open the counter: glyph set-skeleton {name}",
                        master.name
                    ),
                ));
            } else if contours > default_contours {
                out.push(finding(
                    "contour_splits_at_master",
                    Severity::High,
                    format!(
                        "the shape breaks apart at the {} master ({contours} contours against {default_contours})",
                        master.name
                    ),
                    format!(
                        "font set-master --name {} with a heavier pen, or join the strokes: glyph set-skeleton {name}",
                        master.name
                    ),
                ));
            }
        }
    }

    // Terminals: a stroke that ends in its own way, against the font's rule.
    // A level cut on a stem is a detail that the template asks for, not a stray end.
    // A cut end that lands inside another stroke's ink is not an end that a
    // reader sees, so the rule does not apply to it. The review itself asks
    // for such a cut where a round end pokes out of the stroke that it lands
    // on (`junction_bump`).
    let default_terminal = font.style_of(glyph).rules.terminal_default;
    let landed = crate::junction_bumps::landed_ends(font, glyph);
    for (stroke, landed) in glyph.strokes.iter().zip(&landed) {
        // A dot is a stroke that is shorter than the pen width; its round ends form the dot.
        let is_dot = stroke
            .skeleton
            .to_bezpath()
            .map(|p| kurbo::Shape::bounding_box(&p))
            .is_ok_and(|b| b.width().max(b.height()) < pen);
        if is_dot {
            continue;
        }
        for (which, terminal, landed) in [
            ("starts", stroke.start, landed[0]),
            ("ends", stroke.end, landed[1]),
        ] {
            if let Some(t) = terminal
                && t != default_terminal
                && !matches!(t, Terminal::Flat { .. })
                && !(landed && matches!(t, Terminal::Butt | Terminal::Bare))
            {
                out.push(finding(
                    "terminal_off_rule",
                    Severity::Low,
                    format!(
                        "stroke `{}` {which} {} while the font ends strokes {}",
                        stroke.id,
                        terminal_word(t),
                        terminal_word(default_terminal)
                    ),
                    format!(
                        "glyph set-skeleton {name} without that terminal, or font set-style --rules to change the default"
                    ),
                ));
            }
        }
    }

    // Joins: a form that joins on a side must carry its ink to that edge at the
    // height of the connector. Otherwise the connector of the next letter meets white.
    // The skeleton shows where the connector is, and the outline shows whether ink
    // is there. This font cuts terminals level, so a join can stop short while the
    // sidebearing measures nearly nothing.
    if let Some(shaping) = glyph.shaping {
        let path = outline_path(glyph)?;
        for (left, joins) in [(true, shaping.join_left), (false, shaping.join_right)] {
            if joins {
                out.extend(join_gap(glyph, &path, pen, left)?);
            }
        }
    }

    // Reduced forms: the name of a form's position promises where the form sits.
    // The review checks whether the outline keeps that promise.
    if let Some(form) = glyph.reordering.as_ref().and_then(|r| r.half_form) {
        out.extend(form_off_position(font, glyph, form, pen)?);
    }

    // Spacing: the sidebearings that the font's rule would give this shape, against
    // the ones that it has. A part has no spacing of its own: it takes the spacing of
    // its letter.
    if !font.is_part(glyph)
        && let (Some((left, right)), Some((mut wanted_left, mut wanted_right))) = (
            crate::spacing::sidebearings_of(font, glyph)?,
            sidebearings_for(font, glyph, &crate::spacing::font_rule(font))?,
        )
        && font.monospace.is_none()
    {
        // A joining side carries no white. The join is its spacing, and a
        // rule that asked for white there would open a gap in the word.
        if let Some(shaping) = glyph.shaping {
            if shaping.join_left {
                wanted_left = 0.0;
            }
            if shaping.join_right {
                wanted_right = 0.0;
            }
        }
        let slack = pen * 0.5;
        // Ink on the edge of the advance, where the rule asks for white, touches the
        // neighbour in any text. A reader sees that at once, so it is not a nuance:
        // for example, an O with sidebearings of 1 after its drawing grew. This check
        // covers only letters that stand apart. The letters of a headline script, the
        // forms of a joining script and the letters of a cursive hand run into their
        // neighbours by design.
        let set_apart = font.join_style.is_none()
            && glyph.unicodes.first().is_some_and(|c| {
                matches!(
                    crate::score::script_of_char(*c),
                    Some("latin" | "greek" | "cyrillic")
                )
            });
        let touches =
            |have: f64, wanted: f64| set_apart && have < EDGE && wanted - have > pen * 0.25;
        let on_edge = touches(left, wanted_left) || touches(right, wanted_right);
        if on_edge || (left - wanted_left).abs() > slack || (right - wanted_right).abs() > slack {
            out.push(finding(
                "sidebearings_off_family",
                if on_edge { Severity::Medium } else { Severity::Low },
                format!(
                    "{}sidebearings are {} and {} where the font's spacing rule wants {} and {}",
                    if on_edge {
                        "ink reaches the edge of the advance, so it touches its neighbour in text: "
                    } else {
                        ""
                    },
                    tidy(left),
                    tidy(right),
                    tidy(wanted_left),
                    tidy(wanted_right)
                ),
                format!(
                    "font space (the whole font), or glyph set-sidebearings {name} --left {} --right {}",
                    tidy(wanted_left),
                    tidy(wanted_right)
                ),
            ));
        }
    }

    // Aperture: an open letter whose mouth is far narrower than the mouths of the
    // other open letters in the font looks closed at text sizes.
    if glyph
        .unicodes
        .iter()
        .any(|c| crate::measure::APERTURE_LETTERS.contains(c))
        && let Some(aperture) = measure.aperture
        && let (Some(mean), n) = crate::measure::aperture_mean(font)?
        && n > 1
        && aperture < mean * 0.6
    {
        out.push(finding(
            "aperture_closed",
            Severity::Low,
            format!(
                "the aperture of `{name}` is closed: {aperture} x-heights where the font's open letters average {mean}"
            ),
            format!("glyph set-skeleton {name} with the terminals drawn further apart"),
        ));
    }

    // What the eye notices on the drawn outline: steps, slivers, pokes,
    // and a mouth that is shut while its siblings are open.
    let seen = crate::outline_checks::located(font, glyph, pen, &out, false)?;
    spots.extend(seen.iter().map(crate::part_in_users::Spot::from));
    out.extend(seen.into_iter().map(|l| l.finding));
    out.extend(crate::junction_bumps::findings(font, glyph)?);
    out.extend(crate::ends_that_miss::findings(font, glyph)?);
    out.extend(crate::overhang::findings(font, glyph)?);
    // A round dot that rests on the baseline, which the round letters dip under.
    out.extend(crate::round_dots::findings(font, glyph)?);

    // A joined form or a natural variant is drawn from its letter. The review
    // reports a fault in the letter's drawing once, on the letter itself.
    let generated = crate::cursive::JoinForm::of_glyph(glyph).is_some()
        || crate::natural_variation::is_variant(font, name);
    if !generated {
        // A stroke end that stops inside a counter instead of on the stroke
        // that closes it, such as a lead-in of the o that runs into its bowl.
        out.extend(crate::outline_checks::ends_in_counter(font, glyph, pen)?);

        // In a joined font, a tail past the right edge. In a word the join
        // replaces the tail, but the letter on its own still shows it.
        out.extend(crate::cursive::tail_past_edge(font, glyph));

        // A ligature that was drawn from a letter that has been redrawn since. In a
        // word, the reader then sees two shapes of one letter side by side.
        out.extend(ligature_stale(font, glyph));
    }

    // What a comparison with the rest of the font shows: marks, feet,
    // arches, math signs, the dot of ! and ?.
    out.extend(crate::consistency::findings(
        font,
        glyph,
        measured.context()?,
    )?);

    out.sort_by_key(|f| f.severity);
    Ok(out)
}

/// The findings of the review for a glyph that is set full width (an ideograph, a mark
/// of Han text). The review first checks whether the glyph stands on the em. Then it
/// compares the glyph with the rest of its set: its face, its colour and its centre
/// (see `han_evenness`). Last, it reports what the eye notices on its outline: steps,
/// slivers, and strokes that poke through or nearly touch.
fn han_findings<'a>(
    font: &'a Font,
    glyph: &Glyph,
    measured: &Measured<'a>,
    spots: &mut Vec<crate::part_in_users::Spot>,
) -> Result<Vec<Finding>> {
    let name = &glyph.name;
    let mut out = Vec::new();
    let em = f64::from(font.metrics.upm);
    // A combining mark (the kana voicing marks U+3099 and U+309A) is drawn
    // on the character before it and takes no room of its own.
    let combining = glyph.is_mark()
        || (!glyph.unicodes.is_empty()
            && glyph
                .unicodes
                .iter()
                .all(|c| matches!(c, '\u{3099}' | '\u{309A}')));
    if !combining && (glyph.advance - em).abs() >= 0.5 {
        out.push(finding(
            "advance_off_em",
            Severity::Medium,
            format!(
                "stands on an advance of {} where Han text sets every ideograph and mark of its text on the em ({em}): a line of it falls off the grid",
                tidy(glyph.advance)
            ),
            format!("font space {name} (it stands it back on the em, centred in the em box)"),
        ));
    }
    let han = &measured.han;
    out.extend(crate::han_evenness::findings(font, glyph, han)?);
    out.extend(crate::weight_policy::finding(font, glyph));
    out.extend(crate::han_balance::findings(
        font,
        glyph,
        han,
        measured.parts(font),
    )?);
    let pen = font.pen_of(glyph).width;
    let seen = crate::outline_checks::located(font, glyph, pen, &out, true)?;
    spots.extend(seen.iter().map(crate::part_in_users::Spot::from));
    out.extend(seen.into_iter().map(|l| l.finding));
    Ok(out)
}

/// A ligature that has fallen behind a letter drawn again since the
/// ligature was last edited (see `compose::stale_parts`), one remark per
/// part left behind, naming the letter: the word shows two shapes of it.
fn ligature_stale(font: &Font, glyph: &Glyph) -> Vec<Finding> {
    let name = &glyph.name;
    crate::compose::stale_parts(font, glyph)
        .into_iter()
        .map(|p| {
            finding(
                "ligature_stale",
                Severity::Medium,
                format!(
                    "`{}` was drawn again after this ligature was last edited: its `{}-` strokes match it in {} of {}; a word shows two shapes of the letter",
                    p.letter,
                    p.prefix,
                    p.strokes - p.differing.min(p.strokes),
                    p.strokes
                ),
                format!(
                    "glyph redraw-ligature {name} (from its letters as they are now, losing edits of its own; it then follows them), or glyph delete {name}"
                ),
            )
        })
        .collect()
}

/// The ink runs at `scan_y` (from x to x) that an upright stroke of the
/// skeleton passes through. A run counts when a stroke crosses the scan with its
/// tangent within twenty degrees of vertical, and the crossing lies inside
/// the run. The strokes are those of the glyph and of its parts (a part that is
/// drawn from its skeleton), as `crate::parts::Drawing` resolves them.
fn upright_runs(font: &Font, glyph: &Glyph, scan_y: f64) -> Result<Vec<(f64, f64)>> {
    let path = outline_path(glyph)?;
    let runs = ink_runs_at_y(&path, scan_y);
    if runs.is_empty() {
        return Ok(Vec::new());
    }
    // Where each stroke crosses the scan, and whether it is upright there.
    let mut crossings: Vec<(f64, bool)> = Vec::new();
    for stroke in &crate::parts::Drawing::of(font, glyph).strokes {
        let skeleton = stroke.skeleton.to_bezpath()?;
        for seg in skeleton.segments() {
            // Walk the segment in small steps: a crossing is where y passes scan_y.
            const STEPS: usize = 32;
            let mut last = seg.eval(0.0);
            for i in 1..=STEPS {
                let t = i as f64 / STEPS as f64;
                let here = seg.eval(t);
                if (last.y - scan_y) * (here.y - scan_y) <= 0.0 && last.y != here.y {
                    let d = here - last;
                    let upright = d.x.abs() <= d.y.abs() * (20.0_f64).to_radians().tan();
                    let f = (scan_y - last.y) / (here.y - last.y);
                    crossings.push((last.x + d.x * f, upright));
                }
                last = here;
            }
        }
    }
    // A run is a stem when only an upright stroke passes through it. When another
    // stroke also passes through it (a bowl that joins its stem), the run is a
    // junction, and its width covers the two strokes together.
    Ok(runs
        .iter()
        .filter(|(a, b)| {
            let inside: Vec<bool> = crossings
                .iter()
                .filter(|(x, _)| x >= a && x <= b)
                .map(|(_, upright)| *upright)
                .collect();
            !inside.is_empty() && inside.iter().all(|u| *u)
        })
        .copied()
        .collect())
}

/// Whether the glyph is a letter or figure with a stroke drawn upright over at least
/// half the x-height. A stem measurement is about that stroke.
fn has_upright_stem(font: &Font, glyph: &Glyph) -> bool {
    if !glyph.unicodes.iter().any(|c| c.is_alphanumeric()) {
        return false;
    }
    glyph.strokes.iter().any(|s| {
        s.skeleton.to_bezpath().is_ok_and(|p| {
            let b = p.bounding_box();
            b.height() >= font.metrics.x_height * 0.5 && b.width() * 4.0 <= b.height()
        })
    })
}

fn outline_path(glyph: &Glyph) -> Result<BezPath> {
    let mut all = BezPath::new();
    for c in &glyph.outline {
        all.extend(c.path.to_bezpath()?);
    }
    Ok(all)
}

fn json<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

/// The white space between the edge of a joining side and the ink at the height of
/// the connector, with the command that closes it. `None` when the join reaches the edge.
fn join_gap(glyph: &Glyph, path: &BezPath, pen: f64, left: bool) -> Result<Option<Finding>> {
    let name = &glyph.name;
    let (edge, side) = if left {
        (0.0, "left")
    } else {
        (glyph.advance, "right")
    };
    // Distance from the edge inward, so a run past the edge measures negative.
    let short_by = |x: f64| if left { x - edge } else { edge - x };
    let bbox = path.bounding_box();
    let sidebearing = short_by(if left { bbox.x0 } else { bbox.x1 });
    // The connector is the stroke end nearest the edge, and the review measures the
    // join at its height. For a glyph with no strokes, the review measures at its bounds.
    let connector = nearest_stroke_end(glyph, left)?;
    let gap = match connector {
        Some((_, _, y)) => {
            // The connector is a band of ink as tall as the pen. One scan
            // can land on the flat end of a stroke and find nothing. Five scans
            // through the band, of which the review keeps the median, outvote the accident.
            let mut gaps: Vec<f64> = (-2..=2)
                .map(|k| {
                    let runs = ink_runs_at_y(path, y + f64::from(k) * pen * 0.15);
                    let reach = if left {
                        runs.first().map(|r| r.0)
                    } else {
                        runs.last().map(|r| r.1)
                    };
                    reach.map_or(sidebearing, short_by)
                })
                .collect();
            gaps.sort_by(f64::total_cmp);
            gaps[gaps.len() / 2]
        }
        None => sidebearing,
    };
    if gap <= JOIN_SLACK {
        return Ok(None);
    }
    let fix = match connector {
        // The connector itself is short. Either other ink already touches the edge,
        // or the form is built on its letter, and sliding moves strokes, not a
        // component. The command then sets the skeleton with that end at the edge.
        Some((index, at_start, _))
            if !glyph.components.is_empty() || (gap - sidebearing).abs() > JOIN_SLACK =>
        {
            let mut strokes = glyph.strokes.clone();
            let skeleton = strokes[index].skeleton.to_bezpath()?;
            strokes[index].skeleton = SvgPath::from_bezpath(&end_at_x(&skeleton, at_start, edge));
            format!("glyph set-skeleton {name} --strokes '{}'", json(&strokes)?)
        }
        // The whole drawing stops short: slide it to the edge.
        _ => format!("glyph set-sidebearings {name} --{side} 0"),
    };
    Ok(Some(finding(
        "join_short_of_edge",
        Severity::High,
        format!(
            "the join on the {side} stops {} units short of the edge",
            tidy(gap)
        ),
        fix,
    )))
}

/// The end of the connector on one side: of the stroke ends that run toward the
/// edge, the one nearest to it. A stroke end runs toward the edge when it lies
/// within 45 degrees of level; a dot or a stem that touches the edge runs upright
/// and is not a join. Returns the index of the stroke, whether that end is the
/// start of the stroke, and its height. `None` when no stroke end runs toward the edge.
fn nearest_stroke_end(glyph: &Glyph, left: bool) -> Result<Option<(usize, bool, f64)>> {
    let mut best: Option<(f64, usize, bool, f64)> = None;
    for (index, stroke) in glyph.strokes.iter().enumerate() {
        let path = stroke.skeleton.to_bezpath()?;
        let (Some(first), Some(last)) = (path.segments().next(), path.segments().last()) else {
            continue;
        };
        let ends = [
            (true, first.start(), first.eval(0.05) - first.start()),
            (false, last.end(), last.end() - last.eval(0.95)),
        ];
        for (at_start, point, heading) in ends {
            if heading.x.abs() < heading.y.abs() {
                continue;
            }
            let toward_edge = if left { point.x } else { -point.x };
            if best.is_none_or(|b| toward_edge < b.0) {
                best = Some((toward_edge, index, at_start, point.y));
            }
        }
    }
    Ok(best.map(|(_, index, at_start, y)| (index, at_start, y)))
}

/// The skeleton with one end moved to `x`: its first point when `at_start`,
/// else its last.
fn end_at_x(path: &BezPath, at_start: bool, x: f64) -> BezPath {
    let mut elements = path.elements().to_vec();
    let index = if at_start {
        0
    } else {
        elements.len().saturating_sub(1)
    };
    match elements.get_mut(index) {
        Some(PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::QuadTo(_, p))
        | Some(PathEl::CurveTo(_, _, p)) => p.x = x,
        Some(PathEl::ClosePath) | None => {}
    }
    BezPath::from_vec(elements)
}

/// Checks that a reduced form sits where its position promises: a `below` form under
/// the baseline, an `above` form over the x-height. `None` when it does, or
/// when the position promises nothing about height.
fn form_off_position(
    font: &Font,
    glyph: &Glyph,
    form: HalfForm,
    pen: f64,
) -> Result<Option<Finding>> {
    let bbox = outline_path(glyph)?.bounding_box();
    let x_height = font.metrics.x_height;
    // Half the pen width may cross the line: a form that touches its base is drawn
    // up to the base, not through it.
    let slack = pen * 0.5;
    let (code, message, dy) = match form {
        HalfForm::Below if bbox.y1 > slack => (
            "below_form_above_baseline",
            format!(
                "a below form rises to {}, above the baseline it sits under",
                tidy(bbox.y1)
            ),
            -bbox.y1,
        ),
        HalfForm::Above if bbox.y0 < x_height - slack => (
            "above_form_below_x_height",
            format!(
                "an above form drops to {}, below the x-height {} it sits over",
                tidy(bbox.y0),
                tidy(x_height)
            ),
            x_height - bbox.y0,
        ),
        _ => return Ok(None),
    };
    Ok(Some(finding(
        code,
        Severity::High,
        message,
        moved_fix(glyph, dy)?,
    )))
}

/// The command that moves the drawing of the glyph by `dy`. The command rewrites
/// its strokes, places its components again, or does both when the glyph has both.
fn moved_fix(glyph: &Glyph, dy: f64) -> Result<String> {
    let name = &glyph.name;
    let slide = Affine::translate((0.0, dy));
    let mut commands = Vec::new();
    if !glyph.strokes.is_empty() {
        let mut strokes = glyph.strokes.clone();
        for stroke in &mut strokes {
            stroke.skeleton = SvgPath::from_bezpath(&(slide * stroke.skeleton.to_bezpath()?));
        }
        commands.push(format!(
            "glyph set-skeleton {name} --strokes '{}'",
            json(&strokes)?
        ));
    }
    if !glyph.components.is_empty() {
        let mut components = glyph.components.clone();
        for component in &mut components {
            component.transform[5] += dy;
        }
        commands.push(format!(
            "glyph set-components {name} --components '{}'",
            json(&components)?
        ));
    }
    if commands.is_empty() {
        commands.push(format!(
            "glyph set-outline {name} --outline '<json>' moved {} units {}",
            tidy(dy.abs()),
            if dy < 0.0 { "down" } else { "up" }
        ));
    }
    Ok(commands.join(", then "))
}

fn terminal_word(t: Terminal) -> &'static str {
    match t {
        Terminal::Butt | Terminal::Bare => "butt",
        Terminal::Round => "round",
        Terminal::Square => "square",
        Terminal::Flat { .. } => "level",
        Terminal::Ball { .. } => "with a ball",
        Terminal::Serif { .. } => "with a serif",
        Terminal::BracketedSerif { .. } => "with a bracketed serif",
        Terminal::WedgeSerif { .. } => "with a wedge serif",
        Terminal::Beak { .. } => "with a beak",
        Terminal::Flare { .. } => "flared",
    }
}

/// How close to the edge of its advance ink may come before it touches
/// its neighbour, in font units.
const EDGE: f64 = 2.0;

/// The findings of the review about the font as a whole, beside its glyphs. The
/// kerning may wait for `kern auto`, because a different measure than this tool's
/// made it. Or the outlines that the strokes produce were drawn by a different
/// drawing engine than this tool's. Each finding names the one command that
/// fixes it.
pub fn font_findings(font: &Font) -> Vec<Finding> {
    let mut out = Vec::new();
    if font.draw_engine != crate::expand::DRAW_ENGINE
        && font
            .glyphs
            .values()
            .any(|g| !g.baked && !g.strokes.is_empty())
    {
        out.push(finding(
            "outlines_stale",
            Severity::Medium,
            format!(
                "the outlines were drawn by drawing engine {} and this tool draws with {}: a glyph drawn again now may come out different from the one beside it",
                font.draw_engine,
                crate::expand::DRAW_ENGINE
            ),
            "font redraw".into(),
        ));
    }
    let stale: Vec<&Glyph> = font
        .glyphs
        .values()
        .filter(|g| crate::han_compose::laid_out_by_older_rule(g))
        .collect();
    if !stale.is_empty() {
        let named: Vec<String> = stale
            .iter()
            .take(8)
            .map(|g| {
                g.unicodes
                    .first()
                    .map_or_else(|| g.name.clone(), char::to_string)
            })
            .collect();
        let more = if stale.len() > named.len() {
            " …"
        } else {
            ""
        };
        out.push(finding(
            "layout_stale",
            Severity::Medium,
            format!(
                "{} composed Han characters ({}{more}) were laid out by an older layout rule than this tool's (version {}): composed again now, their parts may move",
                stale.len(),
                named.join(" "),
                crate::han_structure::LAYOUT_ENGINE
            ),
            "glyph compose --stale".into(),
        ));
    }
    if let Some(message) = crate::KerningState::of(font).waits_because() {
        out.push(finding(
            "kerning_waits",
            Severity::Medium,
            message,
            "kern auto".into(),
        ));
    }
    out
}

/// How many glyphs one thread of the whole-font review takes at a time:
/// enough that installing what was read once costs nothing beside them, few
/// enough that a font of a few hundred glyphs still keeps every core busy.
const REVIEWED_TOGETHER: usize = 32;

/// One glyph's review, and what its outline checks found when it places
/// parts.
struct Reviewed {
    review: GlyphReview,
    found: Option<Vec<crate::part_in_users::Spot>>,
}

/// Every glyph that has a finding, the worst glyphs first: by the
/// severity of their worst finding, then by how many findings they have.
pub fn review_font(font: &Font) -> Result<Vec<GlyphReview>> {
    Ok(review_font_remembering(font, None)?.reviews)
}

/// A review of the whole font, with what it keeps for the next one.
#[derive(Debug, Clone)]
pub struct FontReview {
    /// What [`review_font`] replies.
    pub reviews: Vec<GlyphReview>,
    /// Each glyph's findings beside the stamp of what they were worked out
    /// from, for the next review (see [`review_font_remembering`]).
    pub remembered: crate::remembered_review::RememberedReview,
    /// How many glyphs this review reviewed, and how many it took from what
    /// an earlier review kept.
    pub reviewed: usize,
    pub kept: usize,
}

/// [`review_font`], taking from `kept` the findings of every glyph whose
/// stamp has not moved since an earlier review kept them (see
/// `remembered_review`). The reply is the reply of a review of every
/// glyph. After an edit to one glyph, only that glyph and the glyphs that
/// read it are reviewed again, unless the edit moves a measure that every
/// glyph is compared with.
pub fn review_font_remembering(
    font: &Font,
    kept: Option<&crate::remembered_review::RememberedReview>,
) -> Result<FontReview> {
    // Measured in the frame that the letters were drawn in (see `Font::upright`).
    let upright = font.upright();
    let font: &Font = &upright;
    // The review finds out once whether the font joins at the middle, for the whole
    // review, not once per joined letter (see `with_mid_known`).
    crate::cursive::with_mid_known(font, || {
        crate::timing::timed("review: every glyph", || review_upright_font(font, kept))
    })
}

/// [`review_font_remembering`] of a font that is already stood upright.
fn review_upright_font(
    font: &Font,
    kept: Option<&crate::remembered_review::RememberedReview>,
) -> Result<FontReview> {
    use crate::remembered_review::{Against, KeptGlyph, KeptSpot, RememberedReview, Stamps};
    use rayon::prelude::*;
    let nothing_kept = RememberedReview::default();
    let kept = kept.unwrap_or(&nothing_kept);
    let mut remembered = RememberedReview::default();
    let stamps = crate::timing::timed("review: stamps", || Stamps::of(font));
    let han = crate::timing::timed("review: han set", || {
        crate::han_evenness::HanSet::of_reusing(font, |g| {
            kept.measure(&g.name, stamps.measure(g)).cloned()
        })
    })?;
    for m in &han.glyphs {
        if let Some(g) = font.glyphs.get(&m.glyph) {
            remembered.keep_measure(&m.glyph, stamps.measure(g), m.clone());
        }
    }
    // Whether the font joins at the middle, as `review_font` read it.
    let mid = crate::cursive::MidKnown::of(font);
    let against = Against::of(&han, mid.joins_at_middle());
    // The forms that the parts have, read once for every character that
    // asks whether a squeezed part has one.
    let parts = crate::han_structure::read_parts(font);
    let glyphs: Vec<&Glyph> = font.ordered_glyphs().collect();
    // The stamp of what each glyph's review reads, and the findings that an
    // earlier review kept for it while that stamp stands.
    let stamped: Vec<(u64, Option<&KeptGlyph>)> =
        crate::timing::timed("review: the stamp of each glyph's review", || {
            let chunks: Vec<Vec<(u64, Option<&KeptGlyph>)>> = glyphs
                .par_chunks(REVIEWED_TOGETHER)
                .map(|chunk| {
                    crate::han_structure::with_parts_read(&parts, font, || {
                        chunk
                            .iter()
                            .map(|g| {
                                let stamp = stamps.review(font, g, &against);
                                (stamp, kept.glyph(&g.name, stamp))
                            })
                            .collect()
                    })
                })
                .collect();
            chunks.into_iter().flatten().collect()
        });
    let again = stamped.iter().filter(|(_, k)| k.is_none()).count();
    crate::timing::note(
        "review: glyphs reviewed again",
        format!("{again} of {}", glyphs.len()),
    );
    // The letters are measured only when a letter is reviewed again.
    let letter_again = glyphs
        .iter()
        .zip(&stamped)
        .any(|(g, (_, k))| k.is_none() && !stamps.on_em(g));
    let measured = Measured {
        context: letter_again
            .then(|| {
                crate::timing::timed("review: context", || crate::consistency::Context::of(font))
            })
            .transpose()?,
        han,
        letters: letter_again
            .then(|| {
                crate::timing::timed("review: letter sets", || {
                    crate::letter_colour::LetterSets::of(font)
                })
            })
            .transpose()?,
        parts: std::sync::OnceLock::new(),
    };
    static EACH: crate::timing::Tally =
        crate::timing::Tally::new("review: each glyph (time added up over the threads)");
    // The review of one glyph reads the font and what was measured once, and
    // changes nothing. So the glyphs are reviewed side by side, a chunk at a
    // time. What was read once about the font stands on each thread that
    // reviews a chunk. The chunks come back in the glyph order.
    let work: Vec<(&Glyph, Option<&KeptGlyph>)> = glyphs
        .iter()
        .zip(&stamped)
        .map(|(g, (_, k))| (*g, *k))
        .collect();
    let chunks: Vec<Result<Vec<Reviewed>>> =
        crate::timing::timed("review: each glyph, side by side", || {
            work.par_chunks(REVIEWED_TOGETHER)
                .map(|chunk| {
                    mid.within(|| {
                        crate::han_structure::with_parts_read(&parts, font, || {
                            chunk
                                .iter()
                                .map(|(glyph, kept)| {
                                    let (findings, found) = match kept {
                                        Some(k) => (
                                            k.findings.clone(),
                                            k.spots.iter().map(Into::into).collect(),
                                        ),
                                        None => {
                                            let mut found = Vec::new();
                                            let findings = EACH.tallied(|| {
                                                review_glyph_in(font, glyph, &measured, &mut found)
                                            })?;
                                            (findings, found)
                                        }
                                    };
                                    Ok(Reviewed {
                                        review: GlyphReview {
                                            glyph: glyph.name.clone(),
                                            findings,
                                        },
                                        found: (!glyph.components.is_empty()).then_some(found),
                                    })
                                })
                                .collect()
                        })
                    })
                })
                .collect()
        });
    EACH.report();
    // What each glyph that places parts found on its own outline, and where.
    // The review of a part counts the users that show its faults from these.
    let mut spots: std::collections::HashMap<String, Vec<crate::part_in_users::Spot>> =
        std::collections::HashMap::new();
    let mut reviews = Vec::with_capacity(glyphs.len());
    // The first error in the glyph order is the one reported.
    for chunk in chunks {
        for reviewed in chunk? {
            if let Some(found) = reviewed.found.filter(|f| !f.is_empty()) {
                spots.insert(reviewed.review.glyph.clone(), found);
            }
            reviews.push(reviewed.review);
        }
    }
    for ((glyph, (stamp, _)), review) in glyphs.iter().zip(&stamped).zip(&reviews) {
        remembered.keep_glyph(
            &glyph.name,
            KeptGlyph {
                stamp: *stamp,
                findings: review.findings.clone(),
                spots: spots
                    .get(&glyph.name)
                    .map_or_else(Vec::new, |s| s.iter().map(KeptSpot::from).collect()),
            },
        );
    }
    // A part's findings where it is used are kept beside the stamps of the
    // part and of the reviews of the glyphs that place it. The parts whose
    // stamp moved are worked out again.
    let review_stamps: std::collections::HashMap<&str, u64> = glyphs
        .iter()
        .zip(&stamped)
        .map(|(g, (stamp, _))| (g.name.as_str(), *stamp))
        .collect();
    let mut kept_parts: std::collections::HashMap<&str, Vec<Finding>> =
        std::collections::HashMap::new();
    let mut part_stamps: Vec<(&str, u64)> = Vec::new();
    let mut fresh_users = std::collections::BTreeMap::new();
    for (name, users) in crate::part_in_users::users_of_parts(font, None) {
        let Some(part) = font.glyphs.get(name) else {
            continue;
        };
        let stamp = stamps.part(part, &users, &review_stamps);
        part_stamps.push((name, stamp));
        match kept.part(name, stamp) {
            Some(findings) => {
                kept_parts.insert(name, findings.to_vec());
            }
            None => {
                fresh_users.insert(name, users);
            }
        }
    }
    crate::timing::note(
        "review: parts worked out again where they are used",
        format!("{} of {}", fresh_users.len(), part_stamps.len()),
    );
    // The users that place a part, whose pens the parts are drawn with.
    let users: Vec<&Glyph> = glyphs
        .iter()
        .copied()
        .filter(|g| !g.components.is_empty())
        .collect();
    let pens = crate::remembered_review::DrawnPens::new(font, &stamps, kept);
    let where_used = crate::timing::timed("review: parts where they are used", || {
        crate::part_in_users::WhereUsed::of_users(font, fresh_users, Some(&spots), &|user| {
            pens.of(user)
        })
    })?;
    pens.keep_in(&mut remembered, &users);
    for (name, stamp) in part_stamps {
        let findings = match kept_parts.remove(name) {
            Some(findings) => findings,
            None => where_used.of_part(name).to_vec(),
        };
        remembered.keep_part(name, stamp, findings);
    }
    for review in &mut reviews {
        let used = remembered.part_findings(&review.glyph);
        if !used.is_empty() {
            review.findings.extend(used.iter().cloned());
            review.findings.sort_by_key(|f| f.severity);
        }
    }
    reviews.retain(|r| !r.findings.is_empty());
    // The review reports a colliding hand pair once, on its left glyph.
    let collisions = crate::timing::timed("review: collisions", || collision_findings(font))?;
    for ([left, _], f) in collisions {
        match reviews.iter_mut().find(|r| r.glyph == left) {
            Some(review) => {
                review.findings.push(f);
                review.findings.sort_by_key(|f| f.severity);
            }
            None => reviews.push(GlyphReview {
                glyph: left,
                findings: vec![f],
            }),
        }
    }
    reviews.sort_by(|a, b| {
        let worst = |r: &GlyphReview| r.findings.iter().map(|f| f.severity).min();
        worst(a)
            .cmp(&worst(b))
            .then_with(|| b.findings.len().cmp(&a.findings.len()))
    });
    Ok(FontReview {
        reviews,
        remembered,
        reviewed: again,
        kept: glyphs.len() - again,
    })
}

/// One row of the list in the Check window of the apps.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckRow {
    /// `problem` for what `check` reports, else the severity word of the finding.
    pub kind: &'static str,
    pub glyph: String,
    pub message: String,
    pub fix: String,
    /// The open notes that are attached to the glyph, so a person sees their own
    /// remark beside the remark of the tool.
    pub notes: Vec<u64>,
}

/// Everything that `check` and `font review` report, as one list, worst first.
/// The list starts with the problems that `check` finds. Then come the findings of
/// the review by severity, and each severity keeps the order of the review. An agent
/// that reads both commands sees the same rows in the same order as a person who
/// reads the Check window.
///
/// `family` holds the findings about this style beside the other styles of its
/// family, as `font review` replies them under `family`. Within a severity they
/// follow the findings about the font itself, and they name no glyph either.
pub fn check_rows(font: &Font, family: &[Finding]) -> Result<Vec<CheckRow>> {
    let reviews = review_font(font)?;
    check_rows_of(font, family, reviews)
}

/// [`check_rows`] with the review of every glyph already worked out:
/// `reviews` is what [`review_font`] replies, or the same taken in part from
/// what an earlier review kept (see [`review_font_remembering`]).
pub fn check_rows_of(
    font: &Font,
    family: &[Finding],
    reviews: Vec<GlyphReview>,
) -> Result<Vec<CheckRow>> {
    // The font is stood upright once for both lists (see `Font::upright`).
    let upright = font.upright();
    let font: &Font = &upright;
    let mut rows: Vec<CheckRow> = crate::lint::check(font)
        .into_iter()
        .map(|p| CheckRow {
            kind: "problem",
            notes: crate::notes::open_about(font, &p.glyph),
            glyph: p.glyph,
            message: p.message,
            fix: p.fix,
        })
        .collect();
    let whole = font_findings(font);
    for severity in [Severity::High, Severity::Medium, Severity::Low] {
        // The findings about the font itself come first: one command fixes each.
        for f in whole
            .iter()
            .chain(family)
            .filter(|f| f.severity == severity)
        {
            rows.push(CheckRow {
                kind: severity.word(),
                glyph: String::new(),
                message: f.message.clone(),
                fix: f.fix.clone(),
                notes: Vec::new(),
            });
        }
        for review in &reviews {
            for f in review.findings.iter().filter(|f| f.severity == severity) {
                rows.push(CheckRow {
                    kind: severity.word(),
                    glyph: review.glyph.clone(),
                    message: f.message.clone(),
                    fix: f.fix.clone(),
                    notes: crate::notes::open_about(font, &review.glyph),
                });
            }
        }
    }
    Ok(rows)
}

/// Works out the findings about a style beside the other styles of its family,
/// for the style as it is now (see [`check_rows`]). It runs on the thread of a
/// [`CheckJob`], because it may read the other styles.
pub type FamilyFindings = Box<dyn FnOnce(&Font) -> Result<Vec<Finding>> + Send>;

/// Works out the review of every glyph for the Check window, on the thread of
/// a [`CheckJob`]: the review that `font review` keeps, so that after an edit
/// only the glyphs that the edit moved are reviewed again. `None` reviews
/// every glyph ([`review_font`]).
pub type GlyphReviews = Box<dyn FnOnce(&Font) -> Result<Vec<GlyphReview>> + Send>;

/// Runs [`check_rows`] on a thread of its own, so a window that shows the rows
/// keeps responding while the review covers a whole font. The window sends the font
/// as it is ([`CheckJob::request`]) and collects the rows on its own thread
/// ([`CheckJob::poll`]). While a run is in progress, only the newest font waits.
/// A burst of edits therefore costs one more run, not one run per edit. Rows from a
/// font that has changed again are never shown.
#[derive(Default)]
pub struct CheckJob {
    running: Option<std::sync::mpsc::Receiver<Vec<CheckRow>>>,
    waiting: Option<(Font, Option<FamilyFindings>, Option<GlyphReviews>)>,
}

impl std::fmt::Debug for CheckJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckJob")
            .field("running", &self.running.is_some())
            .field("waiting", &self.waiting.is_some())
            .finish()
    }
}

impl CheckJob {
    pub fn new() -> Self {
        Self::default()
    }

    /// Review `font`: at once when idle, else after the run in progress.
    /// `family` works out the findings beside the other styles of its family;
    /// `None` for a font of one style.
    /// `reviews` works out the review of every glyph, `None` for a review
    /// that keeps nothing.
    pub fn request(
        &mut self,
        font: Font,
        family: Option<FamilyFindings>,
        reviews: Option<GlyphReviews>,
    ) {
        if self.running.is_some() {
            self.waiting = Some((font, family, reviews));
        } else {
            self.start(font, family, reviews);
        }
    }

    /// The rows of the newest font, once they are ready. When a run finishes for a
    /// font that has changed since, this call starts the next run and returns nothing.
    pub fn poll(&mut self) -> Option<Vec<CheckRow>> {
        let rows = match self.running.as_ref()?.try_recv() {
            Ok(rows) => rows,
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            // The thread ended without an answer: report that as a row.
            Err(std::sync::mpsc::TryRecvError::Disconnected) => vec![CheckRow {
                kind: "problem",
                glyph: String::new(),
                message: "the check stopped before it finished".into(),
                fix: String::new(),
                notes: Vec::new(),
            }],
        };
        self.running = None;
        match self.waiting.take() {
            Some((font, family, reviews)) => {
                self.start(font, family, reviews);
                None
            }
            None => Some(rows),
        }
    }

    /// Whether a review is running or waiting to run.
    pub fn busy(&self) -> bool {
        self.running.is_some() || self.waiting.is_some()
    }

    fn start(&mut self, font: Font, family: Option<FamilyFindings>, reviews: Option<GlyphReviews>) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let problem = |e: Error| CheckRow {
                kind: "problem",
                glyph: String::new(),
                message: e.message,
                fix: e.hint.unwrap_or_default(),
                notes: Vec::new(),
            };
            // A style of the family that cannot be read leaves the font's own
            // rows standing, under a row that says why its findings are missing.
            let (family, unread) = match family.map(|family| family(&font)) {
                Some(Ok(found)) => (found, None),
                Some(Err(e)) => (Vec::new(), Some(e)),
                None => (Vec::new(), None),
            };
            let rows = match reviews {
                Some(reviews) => reviews(&font).and_then(|r| check_rows_of(&font, &family, r)),
                None => check_rows(&font, &family),
            };
            let mut rows = rows.unwrap_or_else(|e| vec![problem(e)]);
            if let Some(e) = unread {
                rows.insert(0, problem(e));
            }
            let _ = tx.send(rows);
        });
        self.running = Some(rx);
    }
}

// Why not the CLI or the UI: the CLI test reviews a template and one broken copy. These tests
// build skeletons by hand: a join that stops short, a reduced form out of its place. The check
// job's thread, and the stale rows that it drops, show on no surface.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_row_names_the_open_notes_pinned_to_its_glyph() {
        use crate::model::{Glyph, Metrics, Note, NoteStatus, NoteTarget};
        let mut font = Font::new("T", "Regular", Metrics::default());
        font.insert_glyph(Glyph::new("a", vec!['a'], 500.0));
        font.insert_glyph(Glyph::new("b", vec!['b'], 500.0));
        let note = |id: u64, target: NoteTarget, status: NoteStatus| Note {
            id,
            author: "owner".into(),
            created: 0,
            text: "too tight".into(),
            target,
            status,
            resolved_by: None,
            resolution: None,
        };
        font.notes = vec![
            note(1, NoteTarget::Glyph { glyph: "a".into() }, NoteStatus::Open),
            note(
                2,
                NoteTarget::Handle {
                    glyph: "a".into(),
                    handle: "handle-stem-0".into(),
                },
                NoteStatus::Resolved,
            ),
            // A note about a word belongs to the word, not to each glyph in it.
            note(
                3,
                NoteTarget::TextRun {
                    text: "ab".into(),
                    glyphs: vec!["a".into(), "b".into()],
                },
                NoteStatus::Open,
            ),
        ];
        let rows = check_rows(&font, &[]).unwrap();
        let of = |g: &str| -> Vec<&CheckRow> { rows.iter().filter(|r| r.glyph == g).collect() };
        assert!(!of("a").is_empty() && !of("b").is_empty(), "{rows:?}");
        assert!(of("a").iter().all(|r| r.notes == [1]), "{rows:?}");
        assert!(of("b").iter().all(|r| r.notes.is_empty()), "{rows:?}");
    }
    use crate::model::{HalfForm, Metrics, Reordering, Shaping, Stroke, StrokeRole};

    fn stroke(id: &str, role: StrokeRole, d: &str) -> Stroke {
        Stroke {
            flourish: None,
            id: id.into(),
            role,
            skeleton: SvgPath::new(d),
            start: None,
            end: None,
            width: Default::default(),
        }
    }

    /// Put the glyph in the font with its outline drawn from its strokes.
    fn drawn(font: &mut Font, glyph: Glyph) -> Glyph {
        let name = glyph.name.clone();
        font.insert_glyph(glyph);
        let outline = crate::expand::expand_named(font, &name, &Default::default()).unwrap();
        let g = font.glyph_mut(&name).unwrap();
        g.outline = outline;
        g.clone()
    }

    fn joining(name: &str, left: bool, right: bool, strokes: Vec<Stroke>) -> Glyph {
        let mut glyph = Glyph::new(name, vec![], 620.0);
        glyph.strokes = strokes;
        glyph.status = GlyphStatus::Derived;
        glyph.shaping = Some(Shaping {
            join_left: left,
            join_right: right,
        });
        glyph
    }

    fn joins(findings: &[Finding]) -> Vec<&Finding> {
        findings
            .iter()
            .filter(|f| f.code == "join_short_of_edge")
            .collect()
    }

    fn strokes_in(fix: &str) -> Vec<Stroke> {
        let (_, json) = fix.split_once("--strokes '").unwrap();
        serde_json::from_str(json.trim_end_matches('\'')).unwrap()
    }

    #[test]
    fn a_join_that_reaches_the_edge_says_nothing() {
        let mut font = Font::new("T", "R", Metrics::default());
        let tooth = stroke("tooth", StrokeRole::Stem, "M 220 80 L 220 420");
        let medial = drawn(
            &mut font,
            joining(
                "beh.medi",
                true,
                true,
                vec![
                    stroke("join_l", StrokeRole::Arm, "M 0 80 L 180 80"),
                    stroke("join_r", StrokeRole::Arm, "M 460 80 L 620 80"),
                    tooth,
                ],
            ),
        );
        assert!(joins(&review_glyph(&font, &medial).unwrap()).is_empty());
    }

    #[test]
    fn a_connector_that_stops_short_is_named_with_its_skeleton_extended() {
        let mut font = Font::new("T", "R", Metrics::default());
        // A dot at the edge keeps the sidebearing at zero. Only the connector
        // stops 80 units short, at its own height.
        let initial = drawn(
            &mut font,
            joining(
                "beh.init",
                true,
                false,
                vec![
                    stroke("join_l", StrokeRole::Arm, "M 80 80 L 180 80"),
                    stroke("tooth", StrokeRole::Stem, "M 220 80 L 220 420"),
                    stroke("dot", StrokeRole::Stem, "M 40 300 L 40 301"),
                ],
            ),
        );
        let findings = review_glyph(&font, &initial).unwrap();
        let [gap] = joins(&findings)[..] else {
            panic!("one join remark: {findings:?}");
        };
        assert_eq!(gap.severity, Severity::High);
        assert_eq!(
            gap.message,
            "the join on the left stops 80 units short of the edge"
        );
        assert!(
            gap.fix
                .starts_with("glyph set-skeleton beh.init --strokes '"),
            "{}",
            gap.fix
        );
        // The worst thing about the glyph comes first.
        assert_eq!(findings[0].code, "join_short_of_edge");

        // The fix is the command that closes it.
        let mut fixed = initial.clone();
        fixed.strokes = strokes_in(&gap.fix);
        let fixed = drawn(&mut font, fixed);
        assert!(joins(&review_glyph(&font, &fixed).unwrap()).is_empty());
    }

    #[test]
    fn a_whole_drawing_that_stops_short_is_slid_to_the_edge() {
        let mut font = Font::new("T", "R", Metrics::default());
        let final_form = drawn(
            &mut font,
            joining(
                "beh.fina",
                false,
                true,
                vec![
                    stroke("join_r", StrokeRole::Arm, "M 460 80 L 540 80"),
                    stroke("tooth", StrokeRole::Stem, "M 220 80 L 220 420"),
                ],
            ),
        );
        let findings = review_glyph(&font, &final_form).unwrap();
        let [gap] = joins(&findings)[..] else {
            panic!("one join remark: {findings:?}");
        };
        assert_eq!(
            gap.message,
            "the join on the right stops 80 units short of the edge"
        );
        assert_eq!(gap.fix, "glyph set-sidebearings beh.fina --right 0");
        // The review does not ask the side that does not join to reach anything.
        assert!(!gap.message.contains("left"));
    }

    fn reduced(name: &str, form: HalfForm, d: &str) -> Glyph {
        let mut glyph = Glyph::new(name, vec![], 300.0);
        glyph.strokes = vec![stroke("s", StrokeRole::Stem, d)];
        glyph.status = GlyphStatus::Derived;
        glyph.reordering = Some(Reordering {
            conjunct_of: vec![],
            half_form: Some(form),
            reph: false,
        });
        glyph
    }

    fn off_position(findings: &[Finding]) -> Option<&Finding> {
        findings.iter().find(|f| {
            f.code.ends_with("_form_above_baseline") || f.code.ends_with("_form_below_x_height")
        })
    }

    #[test]
    fn a_reduced_form_keeps_the_position_its_name_promises() {
        let mut font = Font::new("T", "R", Metrics::default());
        let under = drawn(
            &mut font,
            reduced("ka.below", HalfForm::Below, "M 150 -200 L 150 -60"),
        );
        assert!(off_position(&review_glyph(&font, &under).unwrap()).is_none());
        let over = drawn(
            &mut font,
            reduced("ra.above", HalfForm::Above, "M 150 560 L 150 700"),
        );
        assert!(off_position(&review_glyph(&font, &over).unwrap()).is_none());
        // A half form is raised and shortened, so its height promises nothing.
        let half = drawn(
            &mut font,
            reduced("ka.half", HalfForm::Half, "M 150 -100 L 150 700"),
        );
        assert!(off_position(&review_glyph(&font, &half).unwrap()).is_none());
    }

    #[test]
    fn a_below_form_that_rises_over_the_baseline_is_moved_down() {
        let mut font = Font::new("T", "R", Metrics::default());
        let risen = drawn(
            &mut font,
            reduced("ka.below", HalfForm::Below, "M 150 -100 L 150 100"),
        );
        let findings = review_glyph(&font, &risen).unwrap();
        let remark = off_position(&findings).unwrap();
        assert_eq!(remark.code, "below_form_above_baseline");
        assert_eq!(remark.severity, Severity::High);
        assert_eq!(
            remark.message,
            "a below form rises to 100, above the baseline it sits under"
        );
        let mut fixed = risen.clone();
        fixed.strokes = strokes_in(&remark.fix);
        let fixed = drawn(&mut font, fixed);
        assert!(off_position(&review_glyph(&font, &fixed).unwrap()).is_none());
    }

    #[test]
    fn an_above_form_that_drops_under_the_x_height_is_moved_up() {
        let mut font = Font::new("T", "R", Metrics::default());
        let dropped = drawn(
            &mut font,
            reduced("ra.above", HalfForm::Above, "M 150 300 L 150 700"),
        );
        let findings = review_glyph(&font, &dropped).unwrap();
        let remark = off_position(&findings).unwrap();
        assert_eq!(remark.code, "above_form_below_x_height");
        assert_eq!(
            remark.message,
            "an above form drops to 300, below the x-height 500 it sits over"
        );
        let mut fixed = dropped.clone();
        fixed.strokes = strokes_in(&remark.fix);
        let fixed = drawn(&mut font, fixed);
        assert!(off_position(&review_glyph(&font, &fixed).unwrap()).is_none());
    }

    #[test]
    fn a_burst_of_requests_yields_only_the_newest_fonts_rows() {
        // The apps show only the last rows. From outside, nobody can see which
        // run produced them, or that stale rows never appear.
        let empty = Font::new("T", "R", Metrics::default());
        let mut newest = empty.clone();
        newest.insert_glyph(Glyph::new("a", vec!['a'], 0.0));
        let mut job = CheckJob::new();
        job.request(empty.clone(), None, None);
        job.request(empty, None, None);
        // The newest request's family findings are worked out on the job's
        // thread, for the newest font, and come with the font's own.
        let asked = finding(
            "weight_inverted",
            Severity::Low,
            "Bold is the heavier style".into(),
            "glyph clear-pen a --in-style Bold".into(),
        );
        let family = vec![asked.clone()];
        job.request(
            newest.clone(),
            Some(Box::new(move |font: &Font| {
                assert!(font.glyphs.contains_key("a"));
                Ok(vec![asked])
            })),
            // The reviews too come from the caller, for the newest font: the
            // apps pass the review that `font review` keeps.
            Some(Box::new(|font: &Font| {
                assert!(font.glyphs.contains_key("a"));
                review_font(font)
            })),
        );
        assert!(job.busy());
        let rows = loop {
            if let Some(rows) = job.poll() {
                break rows;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(rows, check_rows(&newest, &family).unwrap());
        assert!(rows.iter().any(|r| r.message == "Bold is the heavier style"
            && r.glyph.is_empty()
            && r.kind == "low"));
        assert!(!job.busy());
        assert!(job.poll().is_none());
    }
}
