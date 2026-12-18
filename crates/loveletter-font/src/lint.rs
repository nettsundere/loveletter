//! Lints: things that will cause trouble later. Each problem names the
//! glyph, describes in plain words what is wrong, and gives the next step.
//! Every surface counts the same problems, so `check`, `score` and the
//! status line agree.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Font, GlyphStatus, Metrics, joining_base};

/// One thing wrong with the font, and the command that answers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Problem {
    pub glyph: String,
    /// A stable name for the kind of problem, for agents.
    pub code: String,
    pub message: String,
    /// The `loveletter` command that answers it.
    pub fix: String,
}

fn problem(glyph: &str, code: &str, message: String, fix: String) -> Problem {
    Problem {
        glyph: glyph.into(),
        code: code.into(),
        message,
        fix,
    }
}

/// Every problem in the font, in glyph order.
pub fn check(font: &Font) -> Vec<Problem> {
    // Ink is measured against the advance in the frame the letters were
    // drawn in: an italic's leaning tops cross its advance by design.
    let upright = font.upright();
    let font: &Font = &upright;
    let mut problems = Vec::new();
    // One command covers every glyph that overshoots, so each problem names
    // the same metrics: the ones the whole font's ink needs.
    let fit_fix = match covering_metrics(font) {
        Some(m) => format!(
            "{}, or shorten the glyph with glyph set-skeleton",
            set_metrics_command(&font.metrics, &m)
        ),
        None => "glyph set-skeleton or font set-metrics".into(),
    };
    // The outlines in the files were drawn by another engine than this
    // tool's: a glyph may hold an outline that its strokes no longer draw,
    // and the font file is built from the outlines. Four coding ligatures
    // shipped that way (one with ink 400 units outside its cells) while this
    // check found nothing.
    if font.draw_engine != crate::expand::DRAW_ENGINE
        && font
            .glyphs
            .values()
            .any(|g| !g.baked && !g.strokes.is_empty())
    {
        problems.push(problem(
            "",
            "outlines_stale",
            format!(
                "the outlines were drawn by drawing engine {} and this tool draws with {}: the font file is built from them as they are",
                font.draw_engine,
                crate::expand::DRAW_ENGINE
            ),
            "font redraw".into(),
        ));
    }
    let mut seen_unicodes = std::collections::BTreeMap::<char, Vec<&str>>::new();
    // The alternates that the build writes a substitution for (an `ss01`
    // form, a swash, a language's own form) are reached through their
    // feature. The build leaves out an alternate whose letter is missing, or
    // a second one for the same letter and feature, and nothing reaches it.
    let alternates: std::collections::BTreeSet<&str> = crate::alternates::substitutions(font)
        .into_iter()
        .flat_map(|s| s.map.into_values())
        .collect();
    for g in font.ordered_glyphs() {
        // A part takes the cell of the letter that places it, and a mark
        // has no cell of its own in a monospace font either.
        let part = font.is_part(g);
        if let Some(width) = font.monospace
            && g.advance != width
            && !g.is_mark()
            && !part
        {
            problems.push(problem(
                &g.name,
                "advance_mismatch",
                format!("advance is {} in a monospace font of {width}", g.advance),
                // A ligature of a word is as wide as its letters until the
                // command puts it on the grid: one cell, then spacers.
                if crate::code_ligatures::is_word_ligature(g) {
                    format!("font set-monospace --advance {width}")
                } else {
                    "font set-monospace".into()
                },
            ));
        }
        // A mark takes no room by nature: it is drawn on its base's anchor,
        // and the engine zeroes its advance, whatever advance the glyph has. A part
        // takes the room of the letter that places it.
        // So do the two joiners, U+200C and U+200D: they say how the letters
        // beside them join, and take no room on the line.
        let joiner = !g.unicodes.is_empty()
            && g.unicodes
                .iter()
                .all(|c| matches!(c, '\u{200c}' | '\u{200d}'));
        if g.advance == 0.0 && g.name != "space" && !g.is_mark() && !part && !joiner {
            problems.push(problem(
                &g.name,
                "zero_advance",
                "advance is 0".into(),
                "glyph set-advance".into(),
            ));
        }
        // A mark attaches through its `_` anchor to a glyph that offers the
        // matching anchor. With no such glyph in the font it can attach to
        // nothing, and the compiler writes no lookup for it. A mark that an
        // accented letter is built from attaches there all the same, because
        // loveletter seats it on its base's ink (see `mark_seating`).
        let seated = font
            .ordered_glyphs()
            .any(|other| other.components.iter().any(|c| c.base == g.name));
        for (group, _) in g.mark_anchors() {
            let has_base = seated
                || font
                    .ordered_glyphs()
                    .any(|other| other.name != g.name && other.base_anchor(group).is_some());
            if !has_base {
                problems.push(problem(
                    &g.name,
                    "mark_without_base",
                    format!("a mark that attaches to `{group}`, which no glyph offers"),
                    format!(
                        "glyph set-anchors <base> --anchors '[{{\"name\":\"{group}\",\"x\":…,\"y\":…}}]' on each glyph it should sit on"
                    ),
                ));
            }
        }
        // These glyphs are reached without a code point of their own:
        // - a ligature, through its parts;
        // - a joining form, through its letter;
        // - a reordering form, through its cluster;
        // - an alternate (a swash, a stylistic set), through its feature;
        // - a joined form or a natural variant, through the letter it stands for;
        // - a jamo's layout form, through the syllables composed of it;
        // - a part (the side caron `caroncomb.alt` of `ď`), through the
        //   letters built from it;
        // - a short form (Thai `yo_ying.short`), through its letter before a
        //   mark below.
        if g.unicodes.is_empty()
            && !seated
            && !part
            && g.components.is_empty()
            && g.ligature_of.is_empty()
            && !crate::code_ligatures::is_code_glyph(g)
            && g.shaping.is_none()
            && g.reordering.is_none()
            && !alternates.contains(g.name.as_str())
            && g.position_form.is_none()
            && g.run_piece.is_none()
            && crate::cursive::JoinForm::of_glyph(g).is_none()
            && !crate::natural_variation::is_variant(font, &g.name)
            && !crate::hangul::is_layout_form(font, &g.name)
            && !crate::short_forms::is_short_form(font, &g.name)
            && !g.name.starts_with('.')
        {
            let (message, fix) = match &g.alternate {
                Some(alt) if !font.glyphs.contains_key(&alt.of) => (
                    format!(
                        "no code point, and an alternate of `{}`, which the font does not have",
                        alt.of
                    ),
                    format!("glyph new {}, or glyph delete {}", alt.of, g.name),
                ),
                Some(alt) => (
                    format!(
                        "no code point, and another glyph is already `{}`'s alternate under the same feature, so nothing reaches this one",
                        alt.of
                    ),
                    format!(
                        "glyph alternate {} --of {} --feature <another>, or glyph delete {}",
                        g.name, alt.of, g.name
                    ),
                ),
                None => ("no code point".into(), "glyph set-unicodes".into()),
            };
            problems.push(problem(&g.name, "no_unicode", message, fix));
        }
        // A form whose letter is missing is left out of the feature code, so
        // the font still builds. Reporting it here makes sure that the
        // omission is not silent.
        if let Some(base) = joining_base(&g.name)
            && g.shaping.is_some()
            && !font.glyphs.contains_key(base)
        {
            problems.push(problem(
                &g.name,
                "joining_without_base",
                format!("a joining form of `{base}`, which the font does not have"),
                format!("glyph new {base}, or glyph delete {}", g.name),
            ));
        }
        // The same holds for a reordering form. One built from a letter that
        // the font does not have, or written with a virama that it does not
        // have, is left out of the feature code. Reporting it here makes sure
        // that the omission is not silent.
        if let Some(reordering) = &g.reordering {
            for letter in reordering.letters(&g.name) {
                if !font.glyphs.contains_key(letter) {
                    problems.push(problem(
                        &g.name,
                        "reordering_without_base",
                        format!(
                            "a reordering form built from `{letter}`, which the font does not have"
                        ),
                        format!("glyph new {letter}, or glyph delete {}", g.name),
                    ));
                }
            }
            if let Some(script) = font.reordering_script(&g.name, reordering)
                && font.virama(script).is_none()
            {
                problems.push(problem(
                    &g.name,
                    "reordering_without_virama",
                    format!(
                        "a reordering form written with a virama (U+{:04X}) the font does not have",
                        script.virama() as u32
                    ),
                    format!(
                        "add a glyph for U+{:04X}, the virama a {} cluster is written with",
                        script.virama() as u32,
                        script.tag()
                    ),
                ));
            }
        }
        // A space is drawn by being empty, and a glyph built of parts or
        // colour layers is drawn by them. This is the rule that `score`
        // counts by.
        if g.status == GlyphStatus::Designed && !crate::score::drawn(g) {
            problems.push(problem(
                &g.name,
                "empty_designed",
                "marked designed but has no strokes or outline".into(),
                "glyph set-skeleton".into(),
            ));
        }
        let mut bbox: Option<kurbo::Rect> = None;
        for c in &g.outline {
            if let Ok(p) = c.path.to_bezpath() {
                if !matches!(p.elements().last(), Some(kurbo::PathEl::ClosePath)) {
                    problems.push(problem(
                        &g.name,
                        "open_contour",
                        "outline contour is not closed".into(),
                        "close the contour with Z".into(),
                    ));
                }
                let b = kurbo::Shape::bounding_box(&p);
                bbox = Some(bbox.map_or(b, |acc| acc.union(b)));
            }
        }
        if let Some(b) = bbox {
            // Overshoot past a line is craft, not a fault. A unit of slack
            // absorbs the error from refitting curves.
            let slack = font.style_of(g).rules.overshoot_most() + 1.0;
            let pen = font.pen_of(g).width;
            // An accented letter's mark, a joined form's joins, a box line,
            // a swash's flourish and a natural variant are held to the lines
            // only as `held_by_lines` decides.
            let accented = accented_or_joined(font, g);
            let held = held_by_lines(font, g);
            if b.y1 > font.metrics.ascender + slack && held {
                problems.push(problem(
                    &g.name,
                    "outline_above_ascender",
                    format!(
                        "outline reaches {:.0}, above the ascender {:.0}",
                        b.y1, font.metrics.ascender
                    ),
                    past_the_lines_fix(font, g, b, &fit_fix),
                ));
            }
            if b.y0 < font.metrics.descender - slack && held {
                problems.push(problem(
                    &g.name,
                    "outline_below_descender",
                    format!(
                        "outline reaches {:.0}, below the descender {:.0}",
                        b.y0, font.metrics.descender
                    ),
                    past_the_lines_fix(font, g, b, &fit_fix),
                ));
            }
            // A mark's ink is measured against the anchor it sits on, not
            // against a box it does not have. The body must sit in the
            // advance; a tail or hook outside the spacing zone (j, f) hangs
            // past it, as in every shipping font.
            let (body_left, body_right) = crate::spacing::body_edges(font, g)
                .ok()
                .flatten()
                .unwrap_or((b.x0, b.x1));
            // An accented letter is its base's body with a mark that may hang
            // past the cell (an ogonek on A in a narrow monospace cell), so
            // only the base's body is measured.
            // A coding ligature hangs over the cells after its own by design,
            // and a swash's flourish hangs over its neighbours: that is what
            // makes it a swash.
            // A ligature of a word on the grid hangs over the cells of its
            // letters in the same way.
            // A part's ink is measured in the letters that place it.
            let swash = g
                .alternate
                .as_ref()
                .is_some_and(|a| matches!(a.feature, crate::model::AlternateFeature::Swsh))
                // A letter with a flourish (`glyph flourish`) is a swash in
                // this: its canopy or its longer bar hangs over its
                // neighbours by design.
                || crate::flourish::is_flourished(font, g);
            // An Indic vowel sign set after its consonant reaches back over
            // the consonant (the hook of Kannada ು, the left arm of Telugu ా),
            // as the scripts' shipping fonts draw it: its ink past its own
            // origin is by design.
            let vowel_sign = g
                .unicodes
                .iter()
                .any(|c| crate::indic_clusters::is_vowel_sign(*c));
            if !g.is_mark()
                && !part
                && !swash
                && !accented
                && !vowel_sign
                && !crate::code_ligatures::is_code_glyph(g)
                && !crate::code_ligatures::is_word_on_grid(font, g)
                && (body_left < -pen || body_right > g.advance + pen)
            {
                problems.push(problem(
                    &g.name,
                    "outline_outside_advance",
                    format!(
                        "outline spans {:.0}..{:.0} against an advance of {:.0}",
                        b.x0, b.x1, g.advance
                    ),
                    // A ligature of a word that has the cell but no spacer
                    // to follow it: the command adds the spacer.
                    match font.monospace {
                        Some(width) if crate::code_ligatures::is_word_ligature(g) => {
                            format!("font set-monospace --advance {width}")
                        }
                        _ => "glyph set-advance or glyph set-skeleton".into(),
                    },
                ));
            }
            // A ligature that spans cells (of operators, or of a word on
            // the grid) is measured against the cells that it spans.
            let cells = g.ligature_of.len() as f64;
            if cells > 1.0
                && g.run_piece.is_none()
                && (crate::code_ligatures::is_code_ligature(g)
                    || crate::code_ligatures::is_word_on_grid(font, g))
                && (b.x0 < -pen || b.x1 > g.advance * cells + pen)
            {
                problems.push(problem(
                    &g.name,
                    "outline_outside_cells",
                    format!(
                        "outline spans {:.0}..{:.0} against the {cells:.0} cells of {:.0} that it stands in",
                        b.x0, b.x1, g.advance
                    ),
                    if g.composed {
                        "font redraw".into()
                    } else {
                        "font redraw, or glyph set-skeleton inside the cells".into()
                    },
                ));
            }
        }
        for u in &g.unicodes {
            seen_unicodes.entry(*u).or_default().push(&g.name);
        }
    }
    for (u, names) in seen_unicodes {
        if names.len() > 1 {
            problems.push(problem(
                names[0],
                "duplicate_unicode",
                format!("U+{:04X} is used by {}", u as u32, names.join(", ")),
                "glyph set-unicodes".into(),
            ));
        }
    }
    // The brief and the pens that the font is drawn with disagree: one of
    // them is stale.
    for d in crate::suggest::brief_disagreements(font) {
        problems.push(problem(
            "",
            "brief_contradicts_pens",
            d.message,
            format!("{}, or {}", d.fix_pens, d.fix_brief),
        ));
    }
    // A glyph built on one the font does not have.
    problems.extend(crate::dependents::dangling_problems(font));
    // A joined font spaced apart by its own kerning or axes.
    problems.extend(crate::join_spacing::letter_spacing_risks(font));
    problems
}

/// What a font about to be shared should state but does not: its copyright,
/// licence and version. These are warnings, not problems. A font without
/// them is still a font, just one not ready to hand out, so they never block
/// `done`.
pub fn licensing_warnings(font: &Font) -> Vec<Problem> {
    let mut warnings = Vec::new();
    if font.info.copyright.is_none() {
        warnings.push(problem(
            "",
            "no_copyright",
            "the font names no copyright: say who made it and when".into(),
            "font set-info --copyright 'Copyright (c) 2026, Your Name'".into(),
        ));
    }
    if font.info.license.is_none() {
        warnings.push(problem(
            "",
            "no_license",
            "the font names no licence: say how it may be used".into(),
            "font set-info --license 'SIL Open Font License 1.1'".into(),
        ));
    }
    if font.info.version.is_none() {
        warnings.push(problem(
            "",
            "no_version",
            "the font names no version: say which release this is".into(),
            "font set-info --version '1.000'".into(),
        ));
    }
    warnings
}

/// The ascender and descender that hold every glyph's drawn ink, when the
/// current ones do not. A heavier pen pushes descenders and ascenders out,
/// and the lines move only when asked (`font set-metrics`, or
/// `font suggest --apply` for the pen it proposes). `None` when the ink fits.
pub fn covering_metrics(font: &Font) -> Option<Metrics> {
    // Only the ink that `check` holds to the lines moves them. A drawing
    // gone wild moves nothing: it must be drawn again, and the lines do not
    // make room for it.
    let ink = font
        .ordered_glyphs()
        .filter(|g| held_by_lines(font, g))
        .filter_map(|g| outline_bounds(&g.outline))
        .filter(|b| !beyond_the_em(&font.metrics, *b));
    metrics_covering(&font.metrics, font.style.rules.overshoot_most(), ink)
}

/// Whether ink reaching to `b` lies more than half an em past the
/// ascender or descender: no tall letter, but a drawing gone wrong (a part
/// turned inside out by a layout, a point typed a digit too long).
fn beyond_the_em(metrics: &Metrics, b: kurbo::Rect) -> bool {
    let half = f64::from(metrics.upm) / 2.0;
    b.y1 > metrics.ascender + half || b.y0 < metrics.descender - half
}

/// The fix for a glyph whose ink is past the lines. A drawing gone wrong
/// is drawn again. One that only reaches a little further is held either
/// by moving the lines (`fit`) or by shortening it.
fn past_the_lines_fix(font: &Font, g: &crate::model::Glyph, b: kurbo::Rect, fit: &str) -> String {
    if !beyond_the_em(&font.metrics, b) {
        return fit.to_owned();
    }
    let name = &g.name;
    match (&g.structure, g.unicodes.first()) {
        (Some(_), Some(c)) => format!(
            "the drawing reaches half an em past the line, so it is broken, not tall: compose it again (`font compose --han {c} --redraw`) or draw it (`glyph set-skeleton {name}`)"
        ),
        _ => format!(
            "the drawing reaches half an em past the line, so it is broken, not tall: draw it again (`glyph set-skeleton {name}`)"
        ),
    }
}

/// An accented letter, or a joined form. An accented letter's mark rises
/// above the ascender (or hangs below the descender) by design, as on every
/// capital with an accent, and the build widens the clip box to its ink. A
/// joined form's joins run inside the x-height band. What reaches past the
/// lines belongs to its letter, and the problem is named on the letter.
fn accented_or_joined(font: &Font, g: &crate::model::Glyph) -> bool {
    g.components.iter().any(|c| {
        font.glyphs
            .get(&c.base)
            .is_some_and(crate::model::Glyph::is_mark)
    }) || crate::cursive::JoinForm::of_glyph(g).is_some()
}

/// Whether `g`'s ink is held to the ascender and descender. These glyphs
/// are not held:
/// - an accented letter or a joined form (see [`accented_or_joined`]);
/// - a terminal symbol, which spans the whole line and runs past it, so
///   that rows of box lines meet without a seam;
/// - a swash, whose flourish past the lines is what makes it a swash;
/// - a letter with a flourish (`glyph flourish`, or a stroke with the role
///   `flourish`): a canopy rises over the ascender by design, as an accent
///   does on a capital, and the build widens the clip box to its ink. The
///   ascender is also a line that the template draws b, d and l to, so
///   raising it for a canopy would redraw those letters;
/// - a natural variant, the hand's wobble around its letter, which answers
///   for it.
fn held_by_lines(font: &Font, g: &crate::model::Glyph) -> bool {
    !accented_or_joined(font, g)
        && !g.unicodes.iter().any(|c| crate::terminal::covers(*c))
        && !g
            .alternate
            .as_ref()
            .is_some_and(|a| matches!(a.feature, crate::model::AlternateFeature::Swsh))
        && !crate::flourish::is_flourished(font, g)
        && !crate::natural_variation::is_variant(font, &g.name)
}

/// The metrics widened to hold `ink`. Overshoot past a line is craft, so a
/// line moves only when the ink passes it by more than the overshoot plus a
/// unit of slack, as `check` counts it.
pub(crate) fn metrics_covering(
    metrics: &Metrics,
    overshoot: f64,
    ink: impl Iterator<Item = kurbo::Rect>,
) -> Option<Metrics> {
    let slack = overshoot + 1.0;
    let (low, high) = ink.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), b| {
        (lo.min(b.y0), hi.max(b.y1))
    });
    let mut fitted = metrics.clone();
    if high > metrics.ascender + slack {
        fitted.ascender = high.ceil();
    }
    if low < metrics.descender - slack {
        fitted.descender = low.floor();
    }
    (fitted != *metrics).then_some(fitted)
}

pub(crate) fn outline_bounds(outline: &[crate::model::Contour]) -> Option<kurbo::Rect> {
    outline
        .iter()
        .filter_map(|c| c.path.to_bezpath().ok())
        .map(|p| kurbo::Shape::bounding_box(&p))
        .reduce(|a, b| a.union(b))
}

/// The exact `font set-metrics` line that moves `from` to `to`, naming only
/// the lines that change.
pub fn set_metrics_command(from: &Metrics, to: &Metrics) -> String {
    let mut cmd = String::from("font set-metrics");
    if to.ascender != from.ascender {
        cmd.push_str(&format!(" --ascender {}", to.ascender));
    }
    if to.descender != from.descender {
        cmd.push_str(&format!(" --descender {}", to.descender));
    }
    cmd
}
