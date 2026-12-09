//! The faults that a person sees when comparing glyphs, not when looking at
//! one glyph alone:
//!
//! - the same mark drawn at a different size, or off the letter's centre;
//! - a foot that lacks the flange that every other foot has;
//! - an arch unlike its siblings' arches (the owner: "h still has the old
//!   boxy arch");
//! - math signs that sit low or look small beside the figures ("+ = sit
//!   low");
//! - an exclamation or question mark whose dot is not under it ("! looks
//!   weird", "! should be lower").
//!
//! Font-wide measurements are taken once per review.

use kurbo::{BezPath, Point, Shape};

use crate::Result;
use crate::measure::{ink_runs_at_x, ink_runs_at_y};
use crate::model::{Font, Glyph, GlyphStatus};
use crate::outline_checks::{Ring, outline_of, rings, strokes_near};
use crate::review::{Finding, Severity};

/// A foot counts as flanged when it is this much wider than its stem, as a
/// fraction of the pen width. A flange reaches out about 0.4 of the pen width
/// on each side. A foot within the second amount counts as plain: a stem that
/// settles toward its foot swells by 0.05.
const FLANGED: f64 = 0.3;
const PLAIN: f64 = 0.1;
/// A foot goes against the font when at least this fraction of the feet in
/// its script and case are of the other kind.
const FEET_NORM: f64 = 0.7;
/// The same mark this much larger or smaller than its median size looks like
/// another mark.
const MARK_SIZE: f64 = 0.15;
/// A mark further off the letter's centre than this fraction of the pen width
/// looks off centre. The drops of Ё sat half a pen width to the right before
/// the owner asked.
const MARK_CENTRE: f64 = 0.2;
/// An arch whose underside differs from `n`'s by this fraction of the
/// x-height, on average across the counter, looks like another arch.
const ARCH: f64 = 0.06;
/// A math sign whose centre lies further than this fraction of the figure
/// height from the middle of the figures sits low or high.
const MATH_AXIS: f64 = 0.08;
/// A plus, less-than, greater-than or multiply sign shorter than this
/// fraction of the figure height looks small beside the figures.
const MATH_SIZE: f64 = 0.4;
/// Letters whose curved terminals a reader compares: the upper and lower
/// ends of c, e, s and a and their Cyrillic twins, and the capitals'.
const TERMINAL_FAMILIES: &[&[char]] = &[
    &[
        'c', 'e', 's', 'a', '\u{441}', '\u{435}', '\u{451}', '\u{437}', '\u{44D}', '\u{455}',
        '\u{430}',
    ],
    &['C', 'S', 'G', '\u{421}', '\u{417}', '\u{42D}', '\u{405}'],
];
/// Flat cuts this many degrees apart look like different cuts.
const TERMINAL_ANGLE: f64 = 20.0;
/// Lowercase letters with a closed bowl, which the bowl of an `a` is
/// compared against.
const BOWL_SIBLINGS: &[char] = &['b', 'd', 'g', 'p', 'q', '\u{431}', '\u{440}', '\u{444}'];
/// An `a` whose bowl is narrower than this fraction of its siblings' bowls
/// looks pinched.
const PINCHED: f64 = 0.55;

fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn whole(v: f64) -> f64 {
    v.round() + 0.0
}

/// The measurements a glyph is compared against, taken once per font.
pub(crate) struct Context {
    lower_feet: (usize, usize),
    upper_feet: (usize, usize),
    marks: Vec<MarkSet>,
    figures: Option<Figures>,
    question_top: Option<f64>,
    arch_n: Option<Vec<f64>>,
    /// How far the font's round letters (o) dip under the baseline.
    round_overshoot: f64,
    /// Each terminal-family glyph's curved terminals.
    terminals: Vec<(String, usize, Vec<TerminalEnd>)>,
    /// The white across the middle of each lowercase bowl sibling's counter.
    bowls: Vec<(String, f64)>,
}

/// One curved terminal as a reader compares it.
#[derive(Clone)]
struct TerminalEnd {
    stroke: String,
    at_start: bool,
    /// Above the middle of the letter.
    upper: bool,
    /// How it is finished: `glyph set-end`'s kind, or a stroke drawn over it.
    finish: String,
    /// A flat cut's angle.
    angle: Option<f64>,
}

fn terminal_family(glyph: &Glyph) -> Option<usize> {
    TERMINAL_FAMILIES
        .iter()
        .position(|f| glyph.unicodes.iter().any(|c| f.contains(c)))
}

/// The glyph's curved terminals: the free ends `glyph aperture` moves.
fn terminal_ends(font: &Font, glyph: &Glyph) -> Result<Vec<TerminalEnd>> {
    if glyph.baked || glyph.strokes.is_empty() {
        return Ok(Vec::new());
    }
    let pen = font.pen_of(glyph).width;
    let ends = crate::aperture::terminals(glyph, pen)?;
    if ends.is_empty() {
        return Ok(Vec::new());
    }
    let reports = crate::expand::stroke_ends(glyph, font.style_of(glyph), &font.metrics)?;
    let upper_case = glyph.unicodes.iter().any(|c| c.is_uppercase());
    let top = if upper_case {
        font.metrics.cap_height
    } else {
        font.metrics.x_height
    }
    .max(1.0);
    let mut out = Vec::new();
    for (i, at_start) in ends {
        let stroke = &glyph.strokes[i];
        let segs: Vec<kurbo::PathSeg> = stroke.skeleton.to_bezpath()?.segments().collect();
        let point = crate::aperture::end_point(&segs, at_start);
        let report = reports
            .get(i)
            .map(|r| if at_start { r.start } else { r.end });
        let capped = !crate::aperture::ornaments_at(glyph, point, pen)?.is_empty();
        let finish = match report {
            _ if capped => "a stroke drawn over it".to_owned(),
            Some(r) => serde_json::to_value(crate::stroke_end::EndChoice::of(Some(r.terminal)))
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default(),
            None => String::new(),
        };
        let angle = match report.map(|r| r.terminal) {
            Some(crate::model::Terminal::Flat { angle_deg }) if !capped => Some(angle_deg),
            _ => None,
        };
        out.push(TerminalEnd {
            stroke: stroke.id.clone(),
            at_start,
            upper: point.y > top / 2.0,
            finish,
            angle,
        });
    }
    Ok(out)
}

struct Figures {
    height: f64,
}

/// The marks one glyph carries: the same shape once or more.
#[derive(Clone)]
struct MarkSet {
    glyph: String,
    /// Capital or not: a mark sits a different distance above each.
    upper: bool,
    holes: usize,
    aspect: f64,
    fill: f64,
    /// Square root of the ink area of one mark.
    size: f64,
    /// Between the mark's bottom and the letter's top, or the top of the
    /// mark under it for a mark stacked on another (`ế`).
    gap: f64,
    /// Stacked on another mark: its gap is compared with the gaps of other
    /// stacked marks.
    stacked: bool,
    /// The horizontal middle of all the ink of the set's marks, so that three
    /// dots in a triangle centre on the middle one.
    centre_x: f64,
    /// Where the set's ink starts and ends, across.
    extent: (f64, f64),
    /// The mark glyph it is placed from, when the letter is built from one.
    mark: Option<String>,
    body_centre_x: Option<f64>,
}

fn drawn(glyph: &Glyph) -> bool {
    glyph.status != GlyphStatus::Placeholder && !glyph.outline.is_empty()
}

fn letter(glyph: &Glyph) -> Option<char> {
    match glyph.unicodes[..] {
        [c] if c.is_alphabetic() => Some(c),
        _ => None,
    }
}

impl Context {
    pub(crate) fn of(font: &Font) -> Result<Context> {
        let mut ctx = Context {
            lower_feet: (0, 0),
            upper_feet: (0, 0),
            marks: Vec::new(),
            figures: None,
            question_top: None,
            arch_n: None,
            round_overshoot: 0.0,
            terminals: Vec::new(),
            bowls: Vec::new(),
        };
        let mut figure_tops = Vec::new();
        // An ideograph is not a sibling of a letter: its dots are not marks,
        // and its stroke ends are not feet (see `crate::line_setting`). Each
        // glyph is measured on its own, in parallel, so a font of thousands
        // of glyphs takes only the combined time of the cores. The results
        // are gathered in the font's order, as one pass would gather them.
        use rayon::prelude::*;
        let glyphs: Vec<&Glyph> = font
            .glyphs
            .values()
            .filter(|g| drawn(g) && !font.full_width(g))
            .collect();
        let reads: Vec<Result<GlyphReading>> = glyphs
            .par_iter()
            .map(|glyph| GlyphReading::of(font, glyph))
            .collect();
        for (glyph, read) in glyphs.into_iter().zip(reads) {
            let read = read?;
            if let Some((upper, kinds)) = read.feet {
                let tally = if upper {
                    &mut ctx.upper_feet
                } else {
                    &mut ctx.lower_feet
                };
                for kind in kinds {
                    match kind {
                        FootKind::Flanged => tally.0 += 1,
                        FootKind::Plain => tally.1 += 1,
                    }
                }
            }
            ctx.marks.extend(read.marks);
            let top = read.top;
            if glyph.unicodes.iter().any(|c| c.is_ascii_digit()) {
                figure_tops.push(top);
            }
            if glyph.unicodes.contains(&'?') {
                ctx.question_top = Some(top);
            }
            if let Some(arch) = read.arch_n {
                ctx.arch_n = arch;
            }
            if let Some(dip) = read.round_overshoot {
                ctx.round_overshoot = dip;
            }
            if let Some(white) = read.bowl_white {
                ctx.bowls.push((glyph.name.clone(), white));
            }
            if let Some((family, ends)) = read.terminals {
                ctx.terminals.push((glyph.name.clone(), family, ends));
            }
        }
        if figure_tops.len() >= 5 {
            figure_tops.sort_by(f64::total_cmp);
            ctx.figures = Some(Figures {
                height: figure_tops[figure_tops.len() / 2],
            });
        }
        Ok(ctx)
    }
}

/// What one glyph adds to the [`Context`], measured from that glyph alone.
struct GlyphReading {
    /// Capital or not, and each of its feet: a letter's only.
    feet: Option<(bool, Vec<FootKind>)>,
    marks: Vec<MarkSet>,
    /// The top of its ink.
    top: f64,
    /// The arch of an `n`: `Some` for an `n` only.
    arch_n: Option<Option<Vec<f64>>>,
    /// How far an `o` dips under the baseline: `Some` for an `o` only.
    round_overshoot: Option<f64>,
    /// The white across a bowl sibling's counter.
    bowl_white: Option<f64>,
    /// A terminal-family glyph's curved terminals, when it has any.
    terminals: Option<(usize, Vec<TerminalEnd>)>,
}

impl GlyphReading {
    fn of(font: &Font, glyph: &Glyph) -> Result<GlyphReading> {
        let path = outline_of(glyph)?;
        let pen = font.pen_of(glyph).width;
        let feet = letter(glyph).map(|c| {
            let upper = c.is_uppercase();
            let kinds = feet(font, &path, pen, upper)
                .into_iter()
                .map(|foot| foot.kind)
                .collect();
            (upper, kinds)
        });
        let marks = mark_set(font, glyph, &path, pen);
        let bbox = path.bounding_box();
        let arch_n = glyph
            .unicodes
            .contains(&'n')
            .then(|| arch_profile(font, &path));
        let round_overshoot = glyph.unicodes.contains(&'o').then(|| (-bbox.y0).max(0.0));
        let bowl_white = if glyph.unicodes.iter().any(|c| BOWL_SIBLINGS.contains(c)) {
            bowl_white(&path)
        } else {
            None
        };
        let terminals = match terminal_family(glyph) {
            Some(family) => {
                let ends = terminal_ends(font, glyph)?;
                (!ends.is_empty()).then_some((family, ends))
            }
            None => None,
        };
        Ok(GlyphReading {
            feet,
            marks,
            top: bbox.y1,
            arch_n,
            round_overshoot,
            bowl_white,
            terminals,
        })
    }
}

/// Every finding that the consistency check reports about one glyph.
pub(crate) fn findings(font: &Font, glyph: &Glyph, ctx: &Context) -> Result<Vec<Finding>> {
    if !drawn(glyph) || font.full_width(glyph) {
        return Ok(Vec::new());
    }
    let name = &glyph.name;
    let path = outline_of(glyph)?;
    let pen = font.pen_of(glyph).width;
    let skeletons = glyph
        .strokes
        .iter()
        .map(|s| s.skeleton.to_bezpath())
        .collect::<Result<Vec<_>>>()?;
    let near = |at: Point| -> Option<String> {
        strokes_near(glyph, &skeletons, at, pen)
            .first()
            .map(|s| (*s).to_owned())
    };
    let mut out = Vec::new();

    // Feet: a foot that goes against the font.
    if let Some(c) = letter(glyph) {
        let upper = c.is_uppercase();
        let (flanged, plain) = if upper {
            ctx.upper_feet
        } else {
            ctx.lower_feet
        };
        let total = flanged + plain;
        let case = if upper { "capital" } else { "lowercase" };
        if total >= 8 {
            for foot in feet(font, &path, pen, upper) {
                let (odd, has, norm, count) = match foot.kind {
                    FootKind::Plain if flanged as f64 >= total as f64 * FEET_NORM => {
                        (true, "no flange", "have one", flanged)
                    }
                    FootKind::Flanged if plain as f64 >= total as f64 * FEET_NORM => {
                        (true, "a flange", "have none", plain)
                    }
                    _ => (false, "", "", 0),
                };
                if !odd {
                    continue;
                }
                let x = whole(foot.x);
                let fix = match near(Point::new(foot.x, 0.0)) {
                    Some(id) if matches!(foot.kind, FootKind::Plain) => format!(
                        "glyph set-skeleton {name} with stroke `{id}` ending on a serif like the other feet"
                    ),
                    Some(id) => format!(
                        "glyph set-skeleton {name} with stroke `{id}` ending plain like the other feet"
                    ),
                    None => format!(
                        "glyph set-outline {name} with the foot at x {x} drawn like the other feet"
                    ),
                };
                out.push(Finding {
                    code: "foot_unlike_siblings".into(),
                    severity: Severity::Medium,
                    message: format!(
                        "the foot at x {x} of `{name}` has {has} where {count} of the font's {total} {case} feet {norm}"
                    ),
                    fix,
                });
            }
        }
    }

    // Marks: the same mark a different size, and a mark off the letter's
    // centre.
    for set in mark_set(font, glyph, &path, pen) {
        let same: Vec<&MarkSet> = ctx
            .marks
            .iter()
            .filter(|m| m.glyph != set.glyph && alike(m, &set))
            .collect();
        if !same.is_empty() {
            let mut sizes: Vec<f64> = same.iter().map(|m| m.size).collect();
            sizes.push(set.size);
            sizes.sort_by(f64::total_cmp);
            let median = sizes[sizes.len() / 2];
            let off = (set.size - median) / median;
            if off.abs() > MARK_SIZE {
                let others: Vec<&str> = same.iter().map(|m| m.glyph.as_str()).take(4).collect();
                out.push(Finding {
                    code: "mark_unlike_siblings".into(),
                    severity: Severity::Medium,
                    message: format!(
                        "the mark on `{name}` is {}% {} than the same mark on {}",
                        whole(off.abs() * 100.0),
                        if off > 0.0 { "larger" } else { "smaller" },
                        others.join(", ")
                    ),
                    fix: format!(
                        "glyph set-outline {name} with the mark scaled by {} to match",
                        tidy(median / set.size)
                    ),
                });
            }
            let mut gaps: Vec<f64> = same
                .iter()
                .filter(|m| m.upper == set.upper && m.stacked == set.stacked)
                .map(|m| m.gap)
                .collect();
            gaps.push(set.gap);
            gaps.sort_by(f64::total_cmp);
            let median_gap = gaps[gaps.len() / 2];
            let dy = set.gap - median_gap;
            if gaps.len() > 1 && dy.abs() > (pen * 0.25).max(median_gap.abs() * 0.3) {
                out.push(Finding {
                    code: "mark_unlike_siblings".into(),
                    severity: Severity::Medium,
                    message: format!(
                        "the mark on `{name}` sits {} units above the letter where the same mark sits {} above elsewhere",
                        whole(set.gap),
                        whole(median_gap)
                    ),
                    fix: format!(
                        "glyph set-outline {name} with the mark moved {} units {}",
                        whole(dy.abs()),
                        if dy > 0.0 { "down" } else { "up" }
                    ),
                });
            }
        }
        if let Some(body) = set.body_centre_x
            && letter(glyph).is_some()
            && !at_named_place(font, glyph, set.mark.as_deref())
        {
            let dx = set.centre_x - body;
            if dx.abs() > pen * MARK_CENTRE {
                out.push(Finding {
                    code: "mark_off_centre".into(),
                    severity: Severity::Medium,
                    message: format!(
                        "the mark on `{name}` sits {} units {} of the letter's top",
                        whole(dx.abs()),
                        if dx > 0.0 { "right" } else { "left" }
                    ),
                    fix: format!(
                        "glyph set-outline {name} with the mark moved {} units {}",
                        whole(dx.abs()),
                        if dx > 0.0 { "left" } else { "right" }
                    ),
                });
            }
        }
    }

    // Arches: the arches of h and m rise from the stem the way n's arch does.
    if glyph.unicodes.iter().any(|c| matches!(c, 'h' | 'm'))
        && let Some(n) = &ctx.arch_n
        && let Some(own) = arch_profile(font, &path)
    {
        let diff = own.iter().zip(n).map(|(a, b)| (a - b).abs()).sum::<f64>() / n.len() as f64;
        if diff > ARCH {
            out.push(Finding {
                code: "arch_unlike_n".into(),
                severity: Severity::Medium,
                message: format!(
                    "the arch of `{name}` is shaped unlike n's: its underside differs by {}% of the x-height across the counter",
                    whole(diff * 100.0)
                ),
                fix: format!("glyph set-skeleton {name} with the arch drawn as n's"),
            });
        }
    }

    // Math signs against the figures.
    if let Some(figures) = &ctx.figures
        && let Some(sign) = glyph
            .unicodes
            .iter()
            .find(|c| matches!(c, '+' | '=' | '−' | '<' | '>' | '×' | '÷' | '±'))
    {
        let b = path.bounding_box();
        let axis = figures.height / 2.0;
        let centre = (b.y0 + b.y1) / 2.0;
        if (centre - axis).abs() > figures.height * MATH_AXIS {
            let dy = axis - centre;
            out.push(Finding {
                code: "math_off_axis".into(),
                severity: Severity::Medium,
                message: format!(
                    "`{name}` is centred at {} where the figures' middle is {}: it sits {}",
                    whole(centre),
                    whole(axis),
                    if dy > 0.0 { "low" } else { "high" }
                ),
                fix: format!(
                    "glyph set-skeleton {name} with every stroke moved {} units {}",
                    whole(dy.abs()),
                    if dy > 0.0 { "up" } else { "down" }
                ),
            });
        }
        if matches!(sign, '+' | '<' | '>' | '×') && b.height() < figures.height * MATH_SIZE {
            out.push(Finding {
                code: "math_small".into(),
                severity: Severity::Medium,
                message: format!(
                    "`{name}` is {} tall where the figures are {}: it reads small beside them",
                    whole(b.height()),
                    whole(figures.height)
                ),
                fix: format!(
                    "glyph set-skeleton {name} scaled by {} about its centre",
                    tidy(figures.height * 0.55 / b.height())
                ),
            });
        }
    }

    // Exclamation and question marks: the dot belongs under the mark.
    if glyph.unicodes.iter().any(|c| matches!(c, '!' | '?')) {
        out.extend(punctuation_fit(font, glyph, &path, pen, ctx)?);
    }

    // The bowl of an `a`: too narrow beside its siblings' bowls.
    if glyph.unicodes.iter().any(|c| matches!(c, 'a' | '\u{430}'))
        && ctx.bowls.len() >= 2
        && let Some(own) = bowl_white(&path)
    {
        let mut whites: Vec<f64> = ctx.bowls.iter().map(|(_, w)| *w).collect();
        whites.sort_by(f64::total_cmp);
        let median = whites[whites.len() / 2];
        if own < median * PINCHED {
            let others: Vec<&str> = ctx.bowls.iter().map(|(n, _)| n.as_str()).take(3).collect();
            out.push(Finding {
                code: "bowl_pinched".into(),
                severity: Severity::Medium,
                message: format!(
                    "the bowl of `{name}` is {} units across where the bowls of {} are about {}: it reads pinched",
                    whole(own),
                    others.join(", "),
                    whole(median)
                ),
                fix: format!(
                    "glyph set-skeleton {name} with the bowl drawn {} units wider",
                    whole(median * 0.8 - own)
                ),
            });
        }
    }

    // Terminals: c, e, s and a end their curves alike.
    if let Some(family) = terminal_family(glyph) {
        out.extend(terminal_findings(font, glyph, family, ctx)?);
    }
    Ok(out)
}

/// A curved terminal finished, placed or cut unlike the same terminal of its
/// siblings (the upper ends of c, s and a; the lower ends of c, e and s).
fn terminal_findings(
    font: &Font,
    glyph: &Glyph,
    family: usize,
    ctx: &Context,
) -> Result<Vec<Finding>> {
    let name = &glyph.name;
    let mut out = Vec::new();
    for end in terminal_ends(font, glyph)? {
        let side = if end.upper { "upper" } else { "lower" };
        let at = if end.at_start { "start" } else { "end" };
        let siblings: Vec<(&str, &TerminalEnd)> = ctx
            .terminals
            .iter()
            .filter(|(n, f, _)| n != name && *f == family)
            .flat_map(|(n, _, ends)| {
                ends.iter()
                    .filter(|e| e.upper == end.upper)
                    .map(move |e| (n.as_str(), e))
            })
            .collect();
        if siblings.len() < 3 {
            continue;
        }
        let names = |pick: &dyn Fn(&TerminalEnd) -> bool| -> String {
            let mut list: Vec<&str> = siblings
                .iter()
                .filter(|(_, e)| pick(e))
                .map(|(n, _)| *n)
                .collect();
            list.dedup();
            list.into_iter().take(3).collect::<Vec<_>>().join(", ")
        };
        // Finish: most siblings end one way and this one another.
        let mut finishes: Vec<&str> = siblings.iter().map(|(_, e)| e.finish.as_str()).collect();
        finishes.sort_unstable();
        let common = finishes
            .chunk_by(|a, b| a == b)
            .max_by_key(|run| run.len())
            .map(|run| (run[0], run.len()));
        if let Some((finish, count)) = common
            && count * 3 >= siblings.len() * 2
            && finish != end.finish
            && !finish.is_empty()
        {
            let fix = if finish == "a stroke drawn over it" {
                format!(
                    "glyph set-skeleton {name} with a cap stroke over the {side} terminal like {}",
                    names(&|e| e.finish == finish)
                )
            } else {
                format!(
                    "glyph set-end {name} --stroke {} --at {at} --kind {finish}",
                    end.stroke
                )
            };
            out.push(Finding {
                code: "terminal_unlike_siblings".into(),
                severity: Severity::Medium,
                message: format!(
                    "the {side} terminal of `{name}` ends {} where {} end {}",
                    finish_words(&end.finish),
                    names(&|e| e.finish == finish),
                    finish_words(finish)
                ),
                fix,
            });
        }
        // Cut: a flat end at another angle than its siblings' flat ends.
        let angles: Vec<f64> = siblings.iter().filter_map(|(_, e)| e.angle).collect();
        if let Some(own) = end.angle
            && angles.len() >= 3
        {
            let mut sorted = angles.clone();
            sorted.sort_by(f64::total_cmp);
            let median = sorted[sorted.len() / 2];
            if (own - median).abs() > TERMINAL_ANGLE {
                out.push(Finding {
                    code: "terminal_unlike_siblings".into(),
                    severity: Severity::Low,
                    message: format!(
                        "the {side} terminal of `{name}` is cut at {}° where its siblings are cut near {}°",
                        whole(own),
                        whole(median)
                    ),
                    fix: format!(
                        "glyph set-end {name} --stroke {} --at {at} --terminal '{{\"kind\":\"flat\",\"angle_deg\":{}}}'",
                        end.stroke,
                        whole(median)
                    ),
                });
            }
        }
    }
    Ok(out)
}

/// How a finish is named in a sentence.
fn finish_words(finish: &str) -> String {
    match finish {
        "" => "plain".into(),
        "a stroke drawn over it" => "under a stroke drawn over it".into(),
        other => other.replace('_', " "),
    }
}

fn alike(a: &MarkSet, b: &MarkSet) -> bool {
    // A mark placed from a mark glyph is that glyph wherever it is placed,
    // and no other. A breve and a circumflex can be drawn at nearly the
    // same size and fill, and in an italic the leaning ends bring them
    // closer still.
    if let (Some(x), Some(y)) = (&a.mark, &b.mark) {
        return x == y;
    }
    a.holes == b.holes
        && (a.aspect - b.aspect).abs() <= 0.15 * a.aspect.max(b.aspect)
        && (a.fill - b.fill).abs() <= 0.08
}

enum FootKind {
    Flanged,
    Plain,
}

struct Foot {
    x: f64,
    kind: FootKind,
}

/// Where upright stems stand on the baseline, and whether each foot carries
/// a flange. A stem is ink that runs straight up from the foot; a bowl
/// touching the baseline leans away and is not a foot.
fn feet(font: &Font, path: &BezPath, pen: f64, upper: bool) -> Vec<Foot> {
    let height = if upper {
        font.metrics.cap_height
    } else {
        font.metrics.x_height
    };
    let stems = ink_runs_at_y(path, height * 0.3);
    let lower = ink_runs_at_y(path, height * 0.12);
    let bottom = ink_runs_at_y(path, 3.0);
    let mut out = Vec::new();
    for &(a, b) in &stems {
        let w = b - a;
        if w > pen * 1.6 {
            continue;
        }
        let c = (a + b) / 2.0;
        let straight = lower.iter().any(|&(p, q)| {
            ((p + q) / 2.0 - c).abs() <= pen * 0.15 && ((q - p) - w).abs() <= pen * 0.3
        });
        if !straight {
            continue;
        }
        let Some(&(p, q)) = bottom.iter().find(|&&(p, q)| p <= c && c <= q) else {
            continue;
        };
        // A stem that runs on through the baseline (j, р, у's tail) has no
        // foot there.
        if ink_runs_at_y(path, -pen * 0.4)
            .iter()
            .any(|&(s, t)| s <= c && c <= t)
        {
            continue;
        }
        // A run along the baseline joining two stems (a pipe, a floor bar)
        // is not a foot.
        let shared = stems
            .iter()
            .filter(|&&(s, t)| (p..=q).contains(&((s + t) / 2.0)))
            .count();
        if shared > 1 {
            continue;
        }
        let foot = q - p;
        // A flange reaches out on both sides of the stem. A bar that runs
        // off one side (E, L, Б) is the letter's floor, not a foot to check.
        let both = a - p >= pen * PLAIN && q - b >= pen * PLAIN;
        let kind = if foot >= w + pen * FLANGED && both {
            FootKind::Flanged
        } else if foot <= w + pen * PLAIN {
            FootKind::Plain
        } else {
            continue;
        };
        out.push(Foot { x: c, kind });
    }
    out
}

/// Whether the mark glyph `mark`, placed in `glyph`, sits at a place that its
/// base defines for it: an anchor of the mark's group on the base. That
/// place is the one that the script or the designer chose, and mark seating
/// keeps it. Examples are a Devanagari vowel sign over the right-hand stem
/// of आ (ओ, औ, ऑ), and the reph of ई. These are off the middle of the top by
/// convention, not by mistake.
fn at_named_place(font: &Font, glyph: &Glyph, mark: Option<&str>) -> bool {
    let Some(mark) = mark.and_then(|m| font.glyphs.get(m)) else {
        return false;
    };
    let Some(base) = glyph
        .components
        .iter()
        .find(|c| font.glyphs.get(&c.base).is_some_and(|g| !g.is_mark()))
        .and_then(|c| font.glyphs.get(&c.base))
    else {
        return false;
    };
    mark.mark_anchors()
        .any(|(group, _)| base.base_anchor(group).is_some())
}

/// The marks that a glyph carries above its body, grouped by shape.
fn mark_set(font: &Font, glyph: &Glyph, path: &BezPath, pen: f64) -> Vec<MarkSet> {
    let all = rings(path);
    // Where each mark glyph placed in the letter puts its ink.
    let placed: Vec<(&str, kurbo::Rect)> = glyph
        .components
        .iter()
        .filter_map(|c| {
            let mark = font.glyphs.get(&c.base).filter(|g| g.is_mark())?;
            let ink = mark
                .outline
                .iter()
                .filter_map(|contour| contour.path.to_bezpath().ok())
                .map(|p| (c.affine() * p).bounding_box())
                .reduce(|a, b| a.union(b))?;
            Some((c.base.as_str(), ink))
        })
        .collect();
    let Some(body) = all
        .iter()
        .filter(|r| !r.hole)
        .max_by(|a, b| a.area.abs().total_cmp(&b.area.abs()))
    else {
        return Vec::new();
    };
    let top = body.bbox.y1;
    let marks: Vec<(&Ring, usize, f64)> = all
        .iter()
        // A mark is ink that a pen would leave. A speck is left to the
        // sliver check.
        .filter(|r| {
            !r.hole
                && r.bbox.y0 >= top - 1.0
                && r.area.abs() < body.area.abs() * 0.25
                && r.area.abs() >= (pen * 0.25).powi(2)
        })
        .map(|r| {
            let holes: Vec<&Ring> = all
                .iter()
                .filter(|h| h.hole && r.bbox.contains(h.bbox.center()))
                .collect();
            let net = r.area.abs() - holes.iter().map(|h| h.area.abs()).sum::<f64>();
            (r, holes.len(), net)
        })
        .collect();
    if marks.is_empty() {
        return Vec::new();
    }
    // A mark is centred on the centre of the letter's top edge. The ends
    // of that band come from the points where the outline crosses into it
    // as well as the points inside it. So a curve stored as a few long
    // pieces measures as wide as the same curve stored as many short ones.
    let floor = top - pen * 0.15;
    let centre_of = |body: &Ring| {
        let n = body.points.len();
        let band: Vec<f64> = (0..n)
            .flat_map(|i| {
                let (a, b) = (body.points[i], body.points[(i + 1) % n]);
                let inside = (a.y >= floor).then_some(a.x);
                let crossing = ((a.y < floor) != (b.y < floor))
                    .then(|| a.x + (floor - a.y) * (b.x - a.x) / (b.y - a.y));
                inside.into_iter().chain(crossing)
            })
            .collect();
        // The place where mark seating centres a mark: the middle of the top
        // band, or the upper half of a capital whose top is a flourish (see
        // `mark_seating::top_middle`).
        let at_top: Vec<kurbo::Point> = band.iter().map(|x| kurbo::Point::new(*x, top)).collect();
        crate::mark_seating::top_middle(
            &at_top,
            &body.points,
            top,
            body.bbox.y0,
            glyph.unicodes.iter().any(|c| c.is_uppercase()),
            kurbo::Affine::IDENTITY,
        )
    };
    // In a letter of two bodies side by side with level tops (ĳ: an i and
    // a j), each mark is centred on the body that it stands over, not on
    // the larger one. A body reaches down below the letter's top. A large
    // mark stands wholly above it (the tonos over the dots of ΐ), and the
    // dots are not centred on it.
    let bodies: Vec<&Ring> = all
        .iter()
        .filter(|r| {
            !r.hole
                && r.area.abs() >= body.area.abs() * 0.25
                && r.bbox.y1 >= floor
                && r.bbox.y0 < floor
        })
        .collect();
    let body_under = |x: f64| -> &Ring {
        if bodies.len() < 2 {
            return body;
        }
        bodies
            .iter()
            .copied()
            .min_by(|a, b| {
                let off = |r: &Ring| (r.bbox.center().x - x).abs();
                (a.bbox.x0 > x || x > a.bbox.x1)
                    .cmp(&(b.bbox.x0 > x || x > b.bbox.x1))
                    .then(off(a).total_cmp(&off(b)))
            })
            .unwrap_or(body)
    };
    // Mark seating places an Arabic mark with an anchor of its own (a hamza,
    // a madda) a gap above the letter's ink in the mark's own column
    // (`mark_seating::seat_marks_by_ink`). So the hamza of لأ stands over the
    // alef's top, not over the taller lam's. The review measures the gap in
    // the same way, or it would measure something other than what the
    // seating placed. The letters' dots carry no anchor, and they keep the
    // template's gap above the letter's top.
    let arabic = font.script_of_glyph(glyph) == Some("arabic");
    let seated_by_column = |ring: &Ring| {
        arabic
            && placed
                .iter()
                .find(|(_, ink)| ink.contains(ring.bbox.center()))
                .and_then(|(name, _)| font.glyphs.get(*name))
                .is_some_and(|mark| {
                    matches!(
                        mark.mark_anchors().map(|(g, _)| g).collect::<Vec<_>>()[..],
                        ["top"] | ["bottom"]
                    )
                })
    };
    let mut sets: Vec<MarkSet> = Vec::new();
    for &(ring, holes, net) in &marks {
        let body_centre_x = centre_of(body_under(ring.bbox.center().x));
        let (w, h) = (ring.bbox.width().max(1.0), ring.bbox.height().max(1.0));
        let letter_top = if seated_by_column(ring) {
            all.iter()
                .filter(|r| !r.hole && !marks.iter().any(|(m, _, _)| std::ptr::eq(*m, *r)))
                .filter_map(|r| top_in_column(r, ring.bbox.x0, ring.bbox.x1))
                .reduce(f64::max)
                .unwrap_or(top)
        } else {
            top
        };
        // The mark that it stands on, when it is stacked: a mark wholly under
        // it that it overlaps horizontally.
        let under = marks
            .iter()
            .map(|(r, _, _)| r.bbox)
            .filter(|b| b.y1 <= ring.bbox.y0 + 1.0 && b.x0 < ring.bbox.x1 && ring.bbox.x0 < b.x1)
            .map(|b| b.y1)
            .reduce(f64::max);
        let candidate = MarkSet {
            glyph: glyph.name.clone(),
            upper: glyph.unicodes.iter().any(|c| c.is_uppercase()),
            holes,
            aspect: h / w,
            fill: net / (w * h),
            size: net.max(0.0).sqrt(),
            gap: ring.bbox.y0 - under.unwrap_or(letter_top),
            stacked: under.is_some(),
            centre_x: ring.bbox.center().x,
            extent: (ring.bbox.x0, ring.bbox.x1),
            mark: placed
                .iter()
                .find(|(_, ink)| ink.contains(ring.bbox.center()))
                .map(|(name, _)| (*name).to_owned()),
            body_centre_x,
        };
        match sets
            .iter_mut()
            .find(|s| alike(s, &candidate) && s.body_centre_x == candidate.body_centre_x)
        {
            Some(set) => {
                // One more of the same mark (the second drop of Ё, the third
                // dot of ث): the centre of the set is the middle of all of them.
                set.extent = (
                    set.extent.0.min(candidate.extent.0),
                    set.extent.1.max(candidate.extent.1),
                );
                set.centre_x = (set.extent.0 + set.extent.1) / 2.0;
                set.size = (set.size + candidate.size) / 2.0;
                set.gap = set.gap.min(candidate.gap);
            }
            None => sets.push(candidate),
        }
    }
    sets
}

/// The highest the ring's ink reaches between `x0` and `x1`: each edge
/// clipped to the column, so a diagonal's top inside the column counts
/// even when none of its vertices lies there. `None` when the ring never
/// enters the column.
fn top_in_column(ring: &Ring, x0: f64, x1: f64) -> Option<f64> {
    let n = ring.points.len();
    (0..n)
        .filter_map(|i| {
            let (a, b) = (ring.points[i], ring.points[(i + 1) % n]);
            if a.x.max(b.x) < x0 || a.x.min(b.x) > x1 {
                return None;
            }
            let y_at = |x: f64| {
                if (b.x - a.x).abs() < 1e-9 {
                    a.y.max(b.y)
                } else {
                    a.y + (x - a.x) * (b.y - a.y) / (b.x - a.x)
                }
            };
            let clipped = |p: Point| {
                if p.x < x0 {
                    y_at(x0)
                } else if p.x > x1 {
                    y_at(x1)
                } else {
                    p.y
                }
            };
            Some(clipped(a).max(clipped(b)))
        })
        .reduce(f64::max)
}

/// The underside of the first arch, across its counter, in x-heights: the
/// lowest ink above the counter's middle at nine columns.
fn arch_profile(font: &Font, path: &BezPath) -> Option<Vec<f64>> {
    let xh = font.metrics.x_height;
    let stems = ink_runs_at_y(path, xh * 0.3);
    let (left, right) = (stems.first()?, stems.get(1)?);
    let (l, r) = (left.1, right.0);
    if r - l < 1.0 {
        return None;
    }
    (1..=9)
        .map(|k| {
            let x = l + (r - l) * k as f64 / 10.0;
            ink_runs_at_x(path, x)
                .into_iter()
                .map(|(a, _)| a)
                .filter(|a| *a > xh * 0.4)
                .reduce(f64::min)
                .map(|a| a / xh)
        })
        .collect()
}

fn punctuation_fit(
    font: &Font,
    glyph: &Glyph,
    path: &BezPath,
    pen: f64,
    ctx: &Context,
) -> Result<Vec<Finding>> {
    let name = &glyph.name;
    let all: Vec<Ring> = rings(path).into_iter().filter(|r| !r.hole).collect();
    let mut out = Vec::new();
    let Some(dot) = all.iter().min_by(|a, b| a.bbox.y1.total_cmp(&b.bbox.y1)) else {
        return Ok(out);
    };
    let above: Vec<&Ring> = all
        .iter()
        .filter(|r| r.bbox.y0 > dot.bbox.y1 - 1.0)
        .collect();
    let Some(mark) = above.iter().min_by(|a, b| a.bbox.y0.total_cmp(&b.bbox.y0)) else {
        return Ok(out);
    };
    // A round dot dips under the baseline as far as the round letters do.
    let overshoot = font.style.rules.overshoot_most().max(ctx.round_overshoot) + 2.0;
    if dot.bbox.y0.abs() > overshoot {
        out.push(Finding {
            code: "punctuation_dot_off_baseline".into(),
            severity: Severity::Medium,
            message: format!(
                "the dot of `{name}` {} the baseline by {} units",
                if dot.bbox.y0 < 0.0 {
                    "hangs below"
                } else {
                    "floats above"
                },
                whole(dot.bbox.y0.abs())
            ),
            fix: format!(
                "glyph set-outline {name} with the dot moved {} units {}",
                whole(dot.bbox.y0.abs()),
                if dot.bbox.y0 < 0.0 { "up" } else { "down" }
            ),
        });
    }
    let gap = mark.bbox.y0 - dot.bbox.y1;
    let dot_h = dot.bbox.height().max(1.0);
    if !(0.3 * dot_h..=2.2 * dot_h).contains(&gap) {
        out.push(Finding {
            code: "punctuation_gap".into(),
            severity: Severity::Medium,
            message: format!(
                "the gap between the dot of `{name}` and the mark above is {} units, {} the dot's own height of {}",
                whole(gap),
                if gap < 0.3 * dot_h { "under a third of" } else { "over twice" },
                whole(dot_h)
            ),
            fix: format!(
                "glyph set-outline {name} with the mark above ending {} units over the dot",
                whole(dot_h * 0.8)
            ),
        });
    }
    // The dot stands under the mark: under the bar of `!`, under the end of
    // the hook of `?`.
    let over = if glyph.unicodes.contains(&'!') {
        mark.bbox.center().x
    } else {
        let low = mark
            .points
            .iter()
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .map_or(mark.bbox.center().x, |p| p.x);
        let runs = ink_runs_at_y(path, mark.bbox.y0 + pen * 0.3);
        runs.iter()
            .map(|(a, b)| (a + b) / 2.0)
            .min_by(|a, b| (a - low).abs().total_cmp(&(b - low).abs()))
            .unwrap_or(low)
    };
    let dx = dot.bbox.center().x - over;
    if dx.abs() > pen * 0.25 {
        out.push(Finding {
            code: "punctuation_dot_off_axis".into(),
            severity: Severity::Medium,
            message: format!(
                "the dot of `{name}` sits {} units {} of the mark above it",
                whole(dx.abs()),
                if dx > 0.0 { "right" } else { "left" }
            ),
            fix: format!(
                "glyph set-outline {name} with the dot moved {} units {}",
                whole(dx.abs()),
                if dx > 0.0 { "left" } else { "right" }
            ),
        });
    }
    // `!` tops out where `?` does.
    if glyph.unicodes.contains(&'!')
        && let Some(q) = ctx.question_top
    {
        let top = path.bounding_box().y1;
        if (top - q).abs() > font.metrics.cap_height * 0.03 {
            out.push(Finding {
                code: "punctuation_height".into(),
                severity: Severity::Medium,
                message: format!(
                    "`{name}` tops out at {} where `?` tops out at {}",
                    whole(top),
                    whole(q)
                ),
                fix: format!(
                    "glyph set-skeleton {name} with the bar ending at {}",
                    whole(q)
                ),
            });
        }
    }
    Ok(out)
}

/// The white across the middle of the glyph's largest counter, which shows
/// how wide a bowl looks. `None` without a counter.
fn bowl_white(path: &BezPath) -> Option<f64> {
    let hole = rings(path)
        .into_iter()
        .filter(|r| r.hole)
        .max_by(|a, b| a.area.abs().total_cmp(&b.area.abs()))?;
    let mid = (hole.bbox.y0 + hole.bbox.y1) / 2.0;
    ink_runs_at_y(path, mid)
        .windows(2)
        .map(|w| (w[0].1, w[1].0))
        .filter(|(a, b)| *a >= hole.bbox.x0 - 1.0 && *b <= hole.bbox.x1 + 1.0)
        .map(|(a, b)| b - a)
        .reduce(f64::max)
}

// Why not the CLI or the UI: moves up to the CLI: `glyph new`, `glyph set-outline` and
// `glyph review` can draw each faulty glyph beside a clean one and read the finding. The
// cases are not written as CLI tests yet.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::model::{Contour, Metrics, SvgPath};
    use crate::review::review_glyph;

    fn put(font: &mut Font, name: &str, c: char, d: &str) {
        let mut glyph = Glyph::new(name, vec![c], 600.0);
        glyph.outline = vec![Contour {
            path: SvgPath::new(d),
        }];
        glyph.status = GlyphStatus::Derived;
        font.insert_glyph(glyph);
    }

    fn codes(font: &Font, name: &str, code: &str) -> Vec<Finding> {
        review_glyph(font, font.glyph(name).unwrap())
            .unwrap()
            .into_iter()
            .filter(|f| f.code == code)
            .collect()
    }

    /// A stem 80 wide at `x`, flanged or plain at its foot.
    fn stem(x: f64, flanged: bool) -> String {
        let (l, r) = (x, x + 80.0);
        if flanged {
            format!(
                "M{},0 L{},0 L{},20 L{r},20 L{r},500 L{l},500 L{l},20 L{},20 Z",
                l - 40.0,
                r + 40.0,
                r + 40.0,
                l - 40.0
            )
        } else {
            format!("M{l},0 L{r},0 L{r},500 L{l},500 Z")
        }
    }

    /// One open bowl with two curved terminals, each finished `end`.
    fn open_bowl(font: &mut Font, name: &str, c: char, end: crate::model::Terminal) {
        let mut glyph = Glyph::new(name, vec![c], 500.0);
        glyph.strokes = vec![crate::model::Stroke {
            flourish: None,
            id: "bowl".into(),
            role: crate::model::StrokeRole::Bowl,
            skeleton: SvgPath::new("M 420 380 C 380 470 120 470 100 250 C 120 30 380 30 420 120"),
            start: Some(end),
            end: Some(end),
            width: Default::default(),
        }];
        glyph.status = GlyphStatus::Derived;
        font.insert_glyph(glyph);
        let outline = crate::expand::expand_named(font, name, &Default::default()).unwrap();
        font.glyph_mut(name).unwrap().outline = outline;
    }

    #[test]
    fn a_terminal_finished_unlike_its_siblings_is_named_with_the_end_to_set() {
        use crate::model::Terminal;
        let mut font = Font::new("T", "R", Metrics::default());
        let flat = Terminal::Flat { angle_deg: 0.0 };
        for (name, c) in [("c", 'c'), ("e", 'e'), ("s", 's'), ("es-cy", '\u{441}')] {
            open_bowl(&mut font, name, c, flat);
        }
        open_bowl(&mut font, "a", 'a', Terminal::Round);
        let found = codes(&font, "a", "terminal_unlike_siblings");
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            found[0].message.contains("ends round where") && found[0].message.ends_with("end flat"),
            "{}",
            found[0].message
        );
        assert!(
            found
                .iter()
                .any(|f| f.fix == "glyph set-end a --stroke bowl --at start --kind flat"),
            "{found:?}"
        );
        // Finished like the rest, it raises no finding.
        open_bowl(&mut font, "a", 'a', flat);
        assert!(codes(&font, "a", "terminal_unlike_siblings").is_empty());
    }

    #[test]
    fn an_a_whose_bowl_is_squeezed_narrow_reads_pinched() {
        let mut font = Font::new("T", "R", Metrics::default());
        let bowl = |white: f64| {
            let x0 = 200.0 - white / 2.0;
            let x1 = 200.0 + white / 2.0;
            format!("M0,0 L400,0 L400,500 L0,500 Z M{x0},100 L{x0},400 L{x1},400 L{x1},100 Z")
        };
        put(&mut font, "d", 'd', &bowl(220.0));
        put(&mut font, "b", 'b', &bowl(220.0));
        put(&mut font, "a", 'a', &bowl(80.0));
        let [pinched] = &codes(&font, "a", "bowl_pinched")[..] else {
            panic!("one pinched remark");
        };
        assert!(
            pinched
                .message
                .starts_with("the bowl of `a` is 80 units across"),
            "{}",
            pinched.message
        );
        put(&mut font, "a", 'a', &bowl(200.0));
        assert!(codes(&font, "a", "bowl_pinched").is_empty());
    }

    #[test]
    fn a_foot_without_the_flange_every_other_foot_has_is_named() {
        let mut font = Font::new("T", "R", Metrics::default());
        for c in ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i'] {
            put(&mut font, &c.to_string(), c, &stem(100.0, true));
        }
        put(
            &mut font,
            "n",
            'n',
            &format!("{} {}", stem(100.0, true), stem(360.0, false)),
        );
        let [foot] = &codes(&font, "n", "foot_unlike_siblings")[..] else {
            panic!("one foot");
        };
        assert!(
            foot.message
                .starts_with("the foot at x 400 of `n` has no flange"),
            "{}",
            foot.message
        );
        put(
            &mut font,
            "n",
            'n',
            &format!("{} {}", stem(100.0, true), stem(360.0, true)),
        );
        assert!(codes(&font, "n", "foot_unlike_siblings").is_empty());
    }

    #[test]
    fn a_stem_running_through_the_baseline_has_no_foot_to_judge() {
        let mut font = Font::new("T", "R", Metrics::default());
        for c in ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i'] {
            put(&mut font, &c.to_string(), c, &stem(100.0, true));
        }
        put(
            &mut font,
            "j",
            'j',
            "M100,-200 L180,-200 L180,500 L100,500 Z",
        );
        assert!(codes(&font, "j", "foot_unlike_siblings").is_empty());
    }

    const BODY: &str = "M40,0 L540,0 L540,700 L40,700 Z";

    fn dots(dx: f64, size: f64) -> String {
        let (a, b) = (150.0 + dx, 350.0 + dx);
        format!(
            "M{a},750 L{},750 L{},{} L{a},{} Z M{b},750 L{},750 L{},{} L{b},{} Z",
            a + size,
            a + size,
            750.0 + size,
            750.0 + size,
            b + size,
            b + size,
            750.0 + size,
            750.0 + size
        )
    }

    #[test]
    fn a_mark_off_the_letters_top_is_named_and_a_centred_one_is_quiet() {
        let mut font = Font::new("T", "R", Metrics::default());
        put(
            &mut font,
            "Io-cy",
            'Ё',
            &format!("{BODY} {}", dots(0.0, 80.0)),
        );
        assert!(codes(&font, "Io-cy", "mark_off_centre").is_empty());
        put(
            &mut font,
            "Io-cy",
            'Ё',
            &format!("{BODY} {}", dots(60.0, 80.0)),
        );
        let [off] = &codes(&font, "Io-cy", "mark_off_centre")[..] else {
            panic!("one remark");
        };
        assert!(
            off.message.contains("sits 60 units right"),
            "{}",
            off.message
        );
        assert!(off.fix.ends_with("moved 60 units left"), "{}", off.fix);
    }

    #[test]
    fn the_same_mark_drawn_smaller_is_named() {
        let mut font = Font::new("T", "R", Metrics::default());
        put(
            &mut font,
            "Io-cy",
            'Ё',
            &format!("{BODY} {}", dots(0.0, 80.0)),
        );
        put(
            &mut font,
            "Yi-cy",
            'Ї',
            &format!("{BODY} {}", dots(0.0, 80.0)),
        );
        put(
            &mut font,
            "Adieresis",
            'Ä',
            &format!("{BODY} {}", dots(0.0, 50.0)),
        );
        let [small] = &codes(&font, "Adieresis", "mark_unlike_siblings")[..] else {
            panic!("one remark");
        };
        assert!(small.message.contains("smaller"), "{}", small.message);
        assert!(codes(&font, "Io-cy", "mark_unlike_siblings").is_empty());
    }

    fn figures(font: &mut Font) {
        for (i, c) in ['0', '1', '2', '3', '4'].into_iter().enumerate() {
            put(
                font,
                &format!("digit{i}"),
                c,
                "M40,0 L500,0 L500,700 L40,700 Z",
            );
        }
    }

    fn plus(centre: f64, half: f64) -> String {
        let (a, b) = (centre - half, centre + half);
        format!(
            "M260,{a} L300,{a} L300,{} L{},{} L{},{} L300,{} L300,{b} L260,{b} L260,{} L{},{} L{},{} L260,{} Z",
            centre - 20.0,
            280.0 + half,
            centre - 20.0,
            280.0 + half,
            centre + 20.0,
            centre + 20.0,
            centre + 20.0,
            280.0 - half,
            centre + 20.0,
            280.0 - half,
            centre - 20.0,
            centre - 20.0
        )
    }

    #[test]
    fn a_math_sign_low_or_small_beside_the_figures_is_named() {
        let mut font = Font::new("T", "R", Metrics::default());
        figures(&mut font);
        put(&mut font, "plus", '+', &plus(285.0, 190.0));
        let [low] = &codes(&font, "plus", "math_off_axis")[..] else {
            panic!("one remark");
        };
        assert!(low.message.ends_with("it sits low"), "{}", low.message);
        put(&mut font, "plus", '+', &plus(350.0, 190.0));
        assert!(codes(&font, "plus", "math_off_axis").is_empty());
        assert!(codes(&font, "plus", "math_small").is_empty());
        put(&mut font, "plus", '+', &plus(350.0, 100.0));
        assert_eq!(codes(&font, "plus", "math_small").len(), 1);
    }

    #[test]
    fn an_exclamation_taller_than_the_question_mark_or_with_a_floating_dot_is_named() {
        let mut font = Font::new("T", "R", Metrics::default());
        put(
            &mut font,
            "question",
            '?',
            "M100,250 L300,250 L300,666 L100,666 Z M160,0 L240,0 L240,80 L160,80 Z",
        );
        put(
            &mut font,
            "exclam",
            '!',
            "M100,200 L180,200 L180,700 L100,700 Z M100,0 L180,0 L180,80 L100,80 Z",
        );
        let [tall] = &codes(&font, "exclam", "punctuation_height")[..] else {
            panic!("one remark");
        };
        assert!(
            tall.message
                .contains("tops out at 700 where `?` tops out at 666"),
            "{}",
            tall.message
        );
        put(
            &mut font,
            "exclam",
            '!',
            "M100,200 L180,200 L180,666 L100,666 Z M100,21 L180,21 L180,101 L100,101 Z",
        );
        assert!(codes(&font, "exclam", "punctuation_height").is_empty());
        let [floats] = &codes(&font, "exclam", "punctuation_dot_off_baseline")[..] else {
            panic!("one remark");
        };
        assert!(
            floats.message.contains("floats above the baseline by 21"),
            "{}",
            floats.message
        );
        put(
            &mut font,
            "exclam",
            '!',
            "M100,200 L180,200 L180,666 L100,666 Z M100,0 L180,0 L180,80 L100,80 Z",
        );
        assert!(codes(&font, "exclam", "punctuation_dot_off_baseline").is_empty());
        assert!(codes(&font, "exclam", "punctuation_dot_off_axis").is_empty());
        assert!(codes(&font, "exclam", "punctuation_gap").is_empty());
    }

    const ROUND_N: &str = "M60,0 L140,0 L140,300 L250,440 L360,300 L360,0 L440,0 L440,440 L380,500 L120,500 L60,440 Z";

    #[test]
    fn an_arch_unlike_ns_is_named() {
        let mut font = Font::new("T", "R", Metrics::default());
        put(&mut font, "n", 'n', ROUND_N);
        put(
            &mut font,
            "h",
            'h',
            "M60,0 L140,0 L140,420 L360,420 L360,0 L440,0 L440,500 L140,500 L140,750 L60,750 Z",
        );
        let [arch] = &codes(&font, "h", "arch_unlike_n")[..] else {
            panic!("one remark");
        };
        assert!(
            arch.message
                .starts_with("the arch of `h` is shaped unlike n's"),
            "{}",
            arch.message
        );
        put(
            &mut font,
            "h",
            'h',
            "M60,0 L140,0 L140,300 L250,440 L360,300 L360,0 L440,0 L440,440 L380,500 L140,500 L140,750 L60,750 L60,440 Z",
        );
        assert!(codes(&font, "h", "arch_unlike_n").is_empty());
    }
}
