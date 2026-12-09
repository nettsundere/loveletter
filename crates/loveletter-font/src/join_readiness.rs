//! Join readiness, and the step that gets a font ready. Joins that are added
//! to a print hand afterwards look added on. The print letters end on stems
//! that run down into the baseline, on rings with no end, and on hooks that
//! turn away from the next letter. Every join then has to grow a tail to
//! reach them. A hand that was drawn to join ends where the join begins. So
//! the choice to join belongs at the start. Before `font join on`, loveletter
//! scores the font. The score reports how many of its letters' ends already
//! plug in, which ends do not and why, and what joining would look like. An
//! end plugs in when it sits near a join height at the letter's edge and runs
//! the way that the join runs.
//!
//! [`convert`] is the other half. As one undo step, it redraws the font's
//! letters from the skeletons of the cursive templates (`latin-cursive`,
//! `cyrillic-cursive`). The skeletons are carried onto this font's lines.
//! Their width is scaled by the ratio between the font's own letters and the
//! print skeletons that those letters came from. They are drawn with the
//! font's own pen and lean by its own slant. Letters that the person drew by
//! hand stay as they are unless the person asks (`redraw`).

use kurbo::{Affine, BezPath, Point, Vec2};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cursive::{DrawnEnds, JoinStyle, drawn_ends, join_style, own_joining_letters};
use crate::model::{Font, Glyph, GlyphStatus, Stroke, SvgPath};
use crate::ops::Op;
use crate::plugs::PlugSide;
use crate::{Error, ErrorCode, Result};

/// How far an end may sit from a join height and still plug in, as a
/// fraction of the x-height (and never less than the pen's width).
const HEIGHT_SHARE: f64 = 0.12;
/// How far an end may sit inside its edge and still plug in, in pen widths.
const EDGE_PENS: f64 = 1.5;
/// How far the direction of an end may turn from the join's direction and
/// still plug in, in degrees.
const ANGLE_DEG: f64 = 30.0;

/// What joining would look like, based on how many ends plug in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JoinQuality {
    /// Most ends plug in. The joins only meet the letters, as they do in a
    /// hand that was drawn to join.
    Clean,
    /// Many ends need a tail to reach the join, and the tails show at those
    /// letters.
    Tails,
    /// Most ends sit away from the join. The joins would look added on, not
    /// written, as in a print hand that was made to join afterwards.
    Retrofit,
}

/// The prediction, with the reason in words.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Prediction {
    pub quality: JoinQuality,
    pub says: String,
}

/// One end of a letter that does not plug in, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NotReady {
    pub glyph: String,
    /// The letter it draws.
    pub letter: String,
    /// `entry` is where the pen starts; `exit` is where it stops.
    pub end: PlugSide,
    /// In words: `its last stroke ends moving down (-90°), where a join
    /// leaves rising at 45°`.
    pub reason: String,
    /// Above (positive) or below the nearest join height, in font units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_off: Option<f64>,
    /// How far inside its edge the end stops, in font units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_off: Option<f64>,
    /// How far the direction of the end turns from the join's direction, in
    /// degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_off_deg: Option<f64>,
}

/// What `font join readiness` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Readiness {
    /// The fraction of letter ends that plug in, from 0 to 1.
    pub score: f64,
    /// The lowercase letters drawn with strokes of their own (an `é` joins
    /// the way its `e` does).
    pub letters: usize,
    /// The letters whose ends both plug in.
    pub letters_ready: usize,
    /// Two for each letter: where the pen starts and where it stops.
    pub ends: usize,
    pub ends_ready: usize,
    /// The average distance that a join would have to bridge, from an end to
    /// where the join meets the letter. It is given in pen widths, and a turn
    /// of 45° counts as one pen width.
    pub mean_reach_pens: f64,
    pub prediction: Prediction,
    /// The interface that the ends are measured against: the font's join
    /// style.
    pub style: JoinStyle,
    /// Every end that does not plug in, in the font's order.
    pub not_ready: Vec<NotReady>,
    pub next_step: String,
}

/// One end, measured against the interface.
struct EndVerdict {
    ready: bool,
    reach: f64,
    why: Option<NotReady>,
}

/// Which way an end runs, in words.
fn heading(t: Vec2) -> &'static str {
    let a = t.y.atan2(t.x).to_degrees();
    match a {
        a if (-30.0..=30.0).contains(&a) => "rightwards",
        a if (30.0..=75.0).contains(&a) => "rising",
        a if (-75.0..=-30.0).contains(&a) => "falling",
        a if (75.0..=105.0).contains(&a) => "up",
        a if (-105.0..=-75.0).contains(&a) => "down",
        _ => "leftwards",
    }
}

fn join_way(angle: f64) -> &'static str {
    if angle.abs() < 15.0 {
        "level"
    } else if angle > 0.0 {
        "rising"
    } else {
        "falling"
    }
}

fn judge_end(
    font: &Font,
    style: &JoinStyle,
    glyph: &Glyph,
    side: PlugSide,
    end: Option<(Point, Vec2)>,
) -> EndVerdict {
    let pen = font.pen_of(glyph).width.max(1.0);
    let xh = font.metrics.x_height.max(1.0);
    let stroke = if side == PlugSide::Entry {
        "first"
    } else {
        "last"
    };
    let letter: String = glyph
        .unicodes
        .first()
        .map(|c| c.to_string())
        .unwrap_or_default();
    let not_ready = |reason: String, h: Option<f64>, e: Option<f64>, a: Option<f64>| NotReady {
        glyph: glyph.name.clone(),
        letter: letter.clone(),
        end: side,
        reason,
        height_off: h.map(round1),
        edge_off: e.map(round1),
        angle_off_deg: a.map(round1),
    };
    let Some((p, t)) = end else {
        return EndVerdict {
            ready: false,
            reach: 3.0,
            why: Some(not_ready(
                format!(
                    "its {stroke} stroke is a closed ring: a join has no end to carry on, so it would grow one"
                ),
                None,
                None,
                None,
            )),
        };
    };
    let edge_x = if side == PlugSide::Entry {
        0.0
    } else {
        glyph.advance
    };
    // The end would join at the nearer of the two heights.
    let high = (p.y - style.high).abs() < (p.y - style.low).abs();
    let (height, angle) = if high {
        (style.high, style.high_angle_deg)
    } else {
        (style.low, style.low_angle_deg)
    };
    let height_off = p.y - height;
    let edge_off = if side == PlugSide::Entry {
        p.x - edge_x
    } else {
        edge_x - p.x
    };
    let runs = t.y.atan2(t.x).to_degrees();
    let angle_off = {
        let d = (runs - angle).rem_euclid(360.0);
        if d > 180.0 { 360.0 - d } else { d }
    };
    let tol_h = (xh * HEIGHT_SHARE).max(pen);
    let tol_e = pen * EDGE_PENS;
    let ok_h = height_off.abs() <= tol_h;
    let ok_e = edge_off.abs() <= tol_e;
    let ok_a = angle_off <= ANGLE_DEG;
    let reach = height_off.hypot(edge_off) / pen + angle_off / 45.0;
    if ok_h && ok_e && ok_a {
        return EndVerdict {
            ready: true,
            reach,
            why: None,
        };
    }
    let which = if high { "high" } else { "low" };
    let mut reasons = Vec::new();
    if !ok_a {
        let moves = if side == PlugSide::Entry {
            "starts moving"
        } else {
            "ends moving"
        };
        let join = if side == PlugSide::Entry {
            "comes in"
        } else {
            "leaves"
        };
        reasons.push(format!(
            "its {stroke} stroke {moves} {} ({runs:.0}°), where a join {join} {} at {angle:.0}°",
            heading(t),
            join_way(angle)
        ));
    }
    if !ok_h {
        reasons.push(format!(
            "it {} {:.0} units {} the {which} join height ({height:.0})",
            if side == PlugSide::Entry {
                "starts"
            } else {
                "ends"
            },
            height_off.abs(),
            if height_off > 0.0 { "above" } else { "below" }
        ));
    }
    if !ok_e {
        let edge = if side == PlugSide::Entry {
            "left"
        } else {
            "right"
        };
        reasons.push(if edge_off > 0.0 {
            format!("it stops {edge_off:.0} units short of its {edge} edge")
        } else {
            format!("it runs {:.0} units past its {edge} edge", -edge_off)
        });
    }
    EndVerdict {
        ready: false,
        reach,
        why: Some(not_ready(
            reasons.join("; "),
            (!ok_h).then_some(height_off),
            (!ok_e).then_some(edge_off),
            (!ok_a).then_some(angle_off),
        )),
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Score the font before its letters join. Each lowercase letter that is
/// drawn with strokes of its own is measured at both ends against the font's
/// join style. This changes nothing.
pub fn readiness(font: &Font) -> Readiness {
    let style = join_style(font);
    let mut letters = 0;
    let mut letters_ready = 0;
    let mut ends_ready = 0;
    let mut reach = 0.0;
    let mut not_ready = Vec::new();
    for g in own_joining_letters(font) {
        let ends = drawn_ends(font, g).unwrap_or(DrawnEnds {
            start: None,
            end: None,
        });
        letters += 1;
        let mut both = true;
        for (side, end) in [(PlugSide::Entry, ends.start), (PlugSide::Exit, ends.end)] {
            let v = judge_end(font, &style, g, side, end);
            reach += v.reach;
            if v.ready {
                ends_ready += 1;
            } else {
                both = false;
            }
            not_ready.extend(v.why);
        }
        if both {
            letters_ready += 1;
        }
    }
    let ends = letters * 2;
    let score = if ends == 0 {
        0.0
    } else {
        (ends_ready as f64 / ends as f64 * 1000.0).round() / 1000.0
    };
    let mean_reach_pens = if ends == 0 {
        0.0
    } else {
        round1(reach / ends as f64)
    };
    let quality = if score >= 0.8 {
        JoinQuality::Clean
    } else if score >= 0.5 {
        JoinQuality::Tails
    } else {
        JoinQuality::Retrofit
    };
    let pct = (score * 100.0).round();
    let says = match quality {
        JoinQuality::Clean => format!(
            "{pct}% of the letter ends plug in: the joins only meet the letters, as in a hand drawn to join"
        ),
        JoinQuality::Tails => format!(
            "{pct}% of the letter ends plug in: the rest grow a tail to reach the join, and it shows at those letters"
        ),
        JoinQuality::Retrofit => format!(
            "only {pct}% of the letter ends plug in: the joins would be added on, not written, as on a print hand"
        ),
    };
    let next_step = if letters == 0 {
        "Draw the lowercase letters with strokes first (`glyph derive --all` accepts the template's), then score again.".to_owned()
    } else if quality == JoinQuality::Clean {
        "Run `font join on`: the letters are drawn to join.".to_owned()
    } else {
        "Run `font join convert` to redraw the letters from the cursive skeletons with this font's pen and proportions (one undo step; letters drawn by hand stay unless --redraw), then `font join on`.".to_owned()
    };
    Readiness {
        score,
        letters,
        letters_ready,
        ends,
        ends_ready,
        mean_reach_pens,
        prediction: Prediction { quality, says },
        style,
        not_ready,
        next_step,
    }
}

/// The next step for a font whose letters are not drawn to join.
pub const NOT_DRAWN_TO_JOIN_HINT: &str = "Run `font join convert` to redraw the letters from the cursive skeletons, or start the font from a cursive template (`latin-cursive`, `cyrillic-cursive`). `font join readiness` names every end that does not plug in. `font join on --force` joins the letters as they are.";

/// The next step for a font whose letters are not drawn to join, when no
/// cursive skeleton is drawn for any of its scripts (a Greek print font):
/// `font join convert` would then keep every letter as it is, so the hint
/// does not name it.
pub const NOT_DRAWN_TO_JOIN_NO_SKELETON_HINT: &str = "No cursive skeleton is drawn for this font's scripts, so `font join convert` has nothing to redraw its letters from. Draw the strokes that lead in and out yourself; `font join readiness` names every end that does not plug in. `font join on --force` joins the letters as they are.";

/// Refuse to join a font whose letters are not drawn to join. Upright print
/// letters end on stems, serifs and rings. A join added to such an end runs
/// through the letter, and the words stop reading (`mid` read as `miel`).
/// The measure is the one that `font join readiness` reports: the font is
/// refused when fewer than half of its letter ends plug in
/// ([`JoinQuality::Retrofit`]). A fresh `latin-basic` font scores 0.09 and
/// `cyrillic-basic` 0.03. The cursive templates score 1.0, and a cursive
/// font with print capitals and figures added scores 0.92. A font with no
/// letter to measure is left to the run, which says what such a font needs.
pub fn refuse_print_letters(font: &Font) -> Result<()> {
    let r = readiness(font);
    if r.letters == 0 || r.prediction.quality != JoinQuality::Retrofit {
        return Ok(());
    }
    let pct = (r.score * 100.0).round();
    Err(Error::new(
        ErrorCode::Validation,
        format!(
            "the letters are not drawn to join: only {} of the {} ends of the {} lowercase letters plug into a join ({pct}%; `font join on` joins from 50%)",
            r.ends_ready, r.ends, r.letters
        ),
    )
    .with_hint(if has_a_cursive_skeleton(font) {
        NOT_DRAWN_TO_JOIN_HINT
    } else {
        NOT_DRAWN_TO_JOIN_NO_SKELETON_HINT
    })
    .with_detail("letters", r.letters)
    .with_detail("ends", r.ends)
    .with_detail("ends_ready", r.ends_ready)
    .with_detail("score", r.score)
    .with_detail("mean_reach_pens", r.mean_reach_pens))
}

/// A letter that convert left as it was, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Kept {
    pub glyph: String,
    pub reason: String,
}

/// What `font join convert` does.
#[derive(Debug, Clone, PartialEq)]
pub struct Conversion {
    /// One undo step; `None` when no letter is redrawn.
    pub op: Option<Op>,
    /// The letters redrawn from the cursive skeletons.
    pub redrawn: Vec<String>,
    /// The letters left as they were, each with the reason.
    pub kept: Vec<Kept>,
    /// The cursive templates that the skeletons came from.
    pub templates: Vec<String>,
    /// How wide the letters are drawn, compared with the cursive skeletons.
    /// This is the median ratio between the widths of this font's letters and
    /// the print skeletons that they were drawn from.
    pub width: f64,
    pub before: Readiness,
    /// The readiness that the font would have after the conversion.
    pub after: Readiness,
}

/// The cursive template for a script, and the print template that its
/// letters are measured against.
/// Whether `font join convert` has a cursive skeleton for at least one of
/// the font's joining letters.
fn has_a_cursive_skeleton(font: &Font) -> bool {
    own_joining_letters(font).any(|g| {
        g.unicodes.iter().filter(|c| c.is_lowercase()).any(|c| {
            crate::score::script_of_char(*c)
                .and_then(templates_for)
                .is_some()
        })
    })
}

fn templates_for(script: &str) -> Option<(&'static str, &'static str)> {
    match script {
        "latin" => Some(("latin-cursive", "latin-basic")),
        "cyrillic" => Some(("cyrillic-cursive", "cyrillic-basic")),
        _ => None,
    }
}

/// The template glyph that draws `c` with strokes of its own.
fn drawn_in(t: &crate::template::Template, c: char) -> Option<&crate::template::TemplateGlyph> {
    t.glyphs.iter().find(|g| {
        g.unicodes.contains(&c)
            && !g.strokes.is_empty()
            && g.alternate.is_none()
            && g.components.is_empty()
    })
}

/// Redraw the font's lowercase letters from the cursive skeletons, fitted to
/// the font. The skeletons are carried onto its lines zone by zone. Their
/// width is scaled by the ratio between its own letters and the print
/// skeletons. They take its pen (the letters take the style's pen again) and
/// its slant. A letter drawn by hand stays as it is unless `redraw` is set.
/// This is one undo step, and the readiness before and after shows what it
/// changed.
pub fn convert(font: &Font, redraw: bool) -> Result<Conversion> {
    let before = readiness(font);
    let mut cache: Vec<(&'static str, crate::template::Template)> = Vec::new();
    fn load(
        cache: &mut Vec<(&'static str, crate::template::Template)>,
        name: &'static str,
    ) -> Result<usize> {
        if let Some(i) = cache.iter().position(|(n, _)| *n == name) {
            return Ok(i);
        }
        cache.push((name, crate::template::builtin(name)?));
        Ok(cache.len() - 1)
    }
    // Each letter with its cursive and print skeletons, or the reason why it
    // stays.
    struct Plan {
        name: String,
        cursive: usize,
        cursive_glyph: usize,
        /// The letter that the cursive template builds this one on (`и` for
        /// `й`), when the template draws it as that letter plus a mark.
        on: Option<char>,
        width_ratio: Option<f64>,
    }
    let mut plans: Vec<Plan> = Vec::new();
    let mut kept: Vec<Kept> = Vec::new();
    let mut templates: Vec<String> = Vec::new();
    let letters: Vec<&Glyph> = own_joining_letters(font).collect();
    for g in &letters {
        let Some(c) = g.unicodes.iter().copied().find(|c| c.is_lowercase()) else {
            continue;
        };
        let Some((cursive_name, print_name)) =
            crate::score::script_of_char(c).and_then(templates_for)
        else {
            kept.push(Kept {
                glyph: g.name.clone(),
                reason: "no cursive skeleton is drawn for its script".into(),
            });
            continue;
        };
        let ci = load(&mut cache, cursive_name)?;
        let t = &cache[ci].1;
        let direct = t
            .glyphs
            .iter()
            .position(|tg| drawn_in(t, c).is_some_and(|d| std::ptr::eq(d, tg)));
        // A letter built on a letter that the template draws. It takes that
        // letter's skeleton, with the font's own mark strokes on it.
        let built_on = || -> Option<(usize, char)> {
            let tg = t
                .glyphs
                .iter()
                .find(|tg| tg.unicodes.contains(&c) && !tg.components.is_empty())?;
            let base = t
                .glyphs
                .iter()
                .position(|b| b.name == tg.components[0].base)?;
            let cb = *t.glyphs[base].unicodes.first()?;
            drawn_in(t, cb).map(|_| (base, cb))
        };
        let (cg, on) = match direct {
            Some(i) => (i, None),
            None => match built_on() {
                Some((i, cb)) => (i, Some(cb)),
                None => {
                    kept.push(Kept {
                        glyph: g.name.clone(),
                        reason: format!("`{cursive_name}` has no skeleton for {c}"),
                    });
                    continue;
                }
            },
        };
        let pi = load(&mut cache, print_name)?;
        let ratio = drawn_in(&cache[pi].1, c)
            .filter(|_| on.is_none())
            .map(|pg| {
                let k = f64::from(font.metrics.upm) / f64::from(cache[pi].1.frame.upm.max(1));
                g.advance / (pg.advance * k).max(1.0)
            });
        if g.baked {
            kept.push(Kept {
                glyph: g.name.clone(),
                reason: "it is baked: its outline is the truth (`glyph unbake` first)".into(),
            });
            continue;
        }
        if g.status == GlyphStatus::Designed && !redraw {
            kept.push(Kept {
                glyph: g.name.clone(),
                reason: "drawn by hand, so it stays (`font join convert --redraw` redraws it too)"
                    .into(),
            });
            // Its width still counts toward how wide this hand is drawn.
            plans.push(Plan {
                name: String::new(),
                cursive: ci,
                cursive_glyph: cg,
                on,
                width_ratio: ratio,
            });
            continue;
        }
        if !templates.iter().any(|t| t == cursive_name) {
            templates.push(cursive_name.to_owned());
        }
        plans.push(Plan {
            name: g.name.clone(),
            cursive: ci,
            cursive_glyph: cg,
            on,
            width_ratio: ratio,
        });
    }
    let mut ratios: Vec<f64> = plans
        .iter()
        .filter_map(|p| p.width_ratio)
        .filter(|r| r.is_finite())
        .collect();
    ratios.sort_by(f64::total_cmp);
    let width = ratios
        .get(ratios.len() / 2)
        .copied()
        .unwrap_or(1.0)
        .clamp(0.6, 1.6);
    let width = (width * 1000.0).round() / 1000.0;
    let mut ops: Vec<Op> = Vec::new();
    let mut redrawn = Vec::new();
    let mut scratch = font.clone();
    // First the letters that the template draws, then the letters that it
    // builds on them.
    let mut ordered: Vec<&Plan> = plans
        .iter()
        .filter(|p| !p.name.is_empty() && p.on.is_none())
        .collect();
    ordered.extend(
        plans
            .iter()
            .filter(|p| !p.name.is_empty() && p.on.is_some()),
    );
    for p in ordered {
        let t = &cache[p.cursive].1;
        let tg = &t.glyphs[p.cursive_glyph];
        let k = f64::from(font.metrics.upm) / f64::from(t.frame.upm.max(1));
        let (from, to) = t.lines_in(font, k);
        let old = font.glyph(&p.name)?;
        let mut drawn = Glyph::new(old.name.clone(), old.unicodes.clone(), tg.advance * k);
        drawn.strokes = tg
            .strokes
            .iter()
            .map(|s| scaled(s, Affine::scale(k)))
            .collect::<Result<Vec<_>>>()?;
        let mut drawn = crate::remap::remap_glyph(font, &drawn, &from, &to)?;
        drawn.strokes = drawn
            .strokes
            .iter()
            .map(|s| scaled(s, Affine::scale_non_uniform(width, 1.0)))
            .collect::<Result<Vec<_>>>()?;
        drawn.advance = (tg.advance * k * width).round();
        // A letter built on another letter, as the template builds it. That
        // letter is placed whole, so that this one joins as that letter does.
        // The font's own mark strokes go on it, centred as they were.
        let mut on_letter: Option<crate::model::Component> = None;
        if let Some(cb) = p.on {
            let Some(base) = scratch
                .ordered_glyphs()
                .find(|b| b.unicodes.contains(&cb) && redrawn.contains(&b.name))
            else {
                kept.push(Kept {
                    glyph: p.name.clone(),
                    reason: format!("it is built on {cb}, which was not redrawn"),
                });
                continue;
            };
            drawn.advance = base.advance;
            let shift = (drawn.advance - old.advance) / 2.0;
            drawn.strokes = mark_strokes(font, old)?
                .iter()
                .map(|s| scaled(s, Affine::translate((shift, 0.0))))
                .collect::<Result<Vec<_>>>()?;
            on_letter = Some(crate::model::Component {
                base: base.name.clone(),
                transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            });
        }
        // Everything else about the letter stays as the font has it: its
        // name, code points, kerning group and notes. The anchors of its marks
        // move with the letter's width.
        let mut glyph = old.clone();
        let stretch = drawn.advance / old.advance.max(1.0);
        glyph.anchors = old
            .anchors
            .iter()
            .filter(|a| a.name != crate::cursive::ENTRY && a.name != crate::cursive::EXIT)
            .map(|a| crate::model::Anchor {
                x: (a.x * stretch * 10.0).round() / 10.0,
                ..a.clone()
            })
            .collect();
        glyph.strokes = drawn.strokes;
        glyph.advance = drawn.advance;
        if let Some(c) = on_letter {
            glyph.components.insert(0, c);
        }
        glyph.shapes = Vec::new();
        glyph.pen = None;
        glyph.pen_scale = None;
        glyph.status = GlyphStatus::Derived;
        glyph.outline = Vec::new();
        scratch.insert_glyph(glyph);
        crate::ops::reexpand(&mut scratch, &p.name)?;
        ops.push(Op::RestoreGlyph {
            glyph: scratch.glyph(&p.name)?.clone(),
        });
        redrawn.push(p.name.clone());
    }
    // The person decides whether to keep or drop a ligature of redrawn
    // letters. The ligature is still drawn as it was, and the report says so.
    for g in font
        .ordered_glyphs()
        .filter(|g| g.ligature_of.len() >= 2 && g.ligature_of.iter().all(|p| redrawn.contains(p)))
    {
        kept.push(Kept {
            glyph: g.name.clone(),
            reason: format!(
                "a ligature of redrawn letters, still drawn as it was (`glyph delete {}` lets its letters join one by one)",
                g.name
            ),
        });
    }
    // The interface that the cursive letters were drawn to is carried with
    // them. A style that the person set stays as the person set it.
    if !ops.is_empty()
        && font.join_style.is_none_or(|s| s.chosen)
        && let Some((_, t)) = cache.iter().find(|(n, _)| templates.iter().any(|m| m == n))
        && let Some(j) = t.join_style
    {
        let k = f64::from(font.metrics.upm) / f64::from(t.frame.upm.max(1));
        let xk = font.metrics.x_height / (t.frame.x_height * k).max(1.0);
        let lean = |deg: f64| (deg.to_radians().tan() / width).atan().to_degrees();
        let style = JoinStyle {
            low: (j.low * k * xk * 10.0).round() / 10.0,
            high: (j.high * k * xk * 10.0).round() / 10.0,
            mid: (j.mid * k * xk * 10.0).round() / 10.0,
            low_angle_deg: (lean(j.low_angle_deg) * 10.0).round() / 10.0,
            high_angle_deg: (lean(j.high_angle_deg) * 10.0).round() / 10.0,
            mid_angle_deg: (lean(j.mid_angle_deg) * 10.0).round() / 10.0,
            overlap: (j.overlap * k * 10.0).round() / 10.0,
            chosen: false,
        };
        style.validate()?;
        ops.push(Op::SetJoinStyle { style: Some(style) });
    }
    let op = (!ops.is_empty()).then(|| Op::Batch {
        label: Some(CONVERT_LABEL.into()),
        ops,
    });
    let after = match &op {
        Some(op) => {
            let mut after = font.clone();
            crate::ops::apply(&mut after, op)?;
            readiness(&after)
        }
        None => before.clone(),
    };
    if op.is_none() && letters.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font has no lowercase letter drawn with strokes to convert",
        )
        .with_hint("Draw the lowercase letters with strokes first (`glyph derive --all` accepts the template's)."));
    }
    Ok(Conversion {
        op,
        redrawn,
        kept,
        templates,
        width,
        before,
        after,
    })
}

/// The name that convert gives to its one undo step.
pub const CONVERT_LABEL: &str = "redraw the letters from the cursive skeletons";

/// A letter's mark strokes: those that lie wholly above the x-height or
/// below the baseline (such as the breve of a `й` that is drawn in one piece
/// with its `и`).
fn mark_strokes(font: &Font, glyph: &Glyph) -> Result<Vec<Stroke>> {
    use kurbo::Shape;
    let xh = font.metrics.x_height;
    let mut out = Vec::new();
    for s in &glyph.strokes {
        let b = s.skeleton.to_bezpath()?.bounding_box();
        if b.y0 > xh * 0.9 || b.y1 < 0.0 {
            out.push(s.clone());
        }
    }
    Ok(out)
}

fn scaled(stroke: &Stroke, by: Affine) -> Result<Stroke> {
    let path: BezPath = by * stroke.skeleton.to_bezpath()?;
    Ok(Stroke {
        skeleton: SvgPath::from_bezpath(&path),
        ..stroke.clone()
    })
}
