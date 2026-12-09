//! `glyph compose-from-letter`: a new glyph built from another letter's own
//! strokes, with mechanical tweaks, instead of tracing a drawing or hand-
//! editing forty strokes. The source is a letter that the font already draws
//! (`p q b d n m a …`). The tweaks are named differences between letters:
//! mirror (b → d), open a bowl (o → c), close a bowl (c → o), add a bar
//! (l → t) and lengthen a tail (p's descender). Copying the font's own
//! strokes keeps the pen's thin letterforms, which tracing a chart would
//! mangle. Naming the tweaks makes the repeated edits mechanical.

use kurbo::{Affine, BezPath, PathEl, Point, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Font, Glyph, Stroke, StrokeRole, SvgPath, validate_glyph_name};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// The tweaks applied to the source letter's strokes, in one fixed order:
/// mirror, open/close the bowl, lengthen the tail, then add the bar. The
/// bar is laid across whatever the earlier tweaks left, at the x-height
/// (or `bar_at`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComposeTweaks {
    /// Reflect every stroke left-right about the advance's middle (b → d,
    /// p → q).
    #[serde(default)]
    pub mirror: bool,
    /// Open each closed bowl stroke: drop the closing segment (o → c). An
    /// already-open bowl is left alone.
    #[serde(default)]
    pub open_bowl: bool,
    /// Close each open bowl stroke with a straight line back to its start
    /// (c → o). A stroke whose role is `bowl` counts as a bowl.
    #[serde(default)]
    pub close_bowl: bool,
    /// Add a crossbar stroke across the ink's width at `bar_at` (the
    /// x-height when omitted).
    #[serde(default)]
    pub add_bar: bool,
    /// The crossbar's height; the x-height when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar_at: Option<f64>,
    /// Extend the deepest open end of the strokes straight downward by this
    /// many units (a longer tail on p or q).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lengthen_tail: Option<f64>,
}

impl ComposeTweaks {
    fn validate(&self) -> Result<()> {
        if self.open_bowl && self.close_bowl {
            return Err(Error::new(
                ErrorCode::Validation,
                "a bowl cannot be opened and closed in one step",
            )
            .with_hint("Pass --open-bowl or --close-bowl, not both."));
        }
        if let Some(amount) = self.lengthen_tail
            && !(amount.is_finite() && amount > 0.0)
        {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("`--lengthen-tail {amount}` is not a positive length"),
            )
            .with_hint("Pass --lengthen-tail with a positive number of font units."));
        }
        if let Some(y) = self.bar_at
            && !y.is_finite()
        {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("`--bar-at {y}` is not a number"),
            )
            .with_hint("Pass --bar-at with a height in font units."));
        }
        Ok(())
    }
}

/// Whether the glyph was built, or left alone because it is drawn by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ComposeStatus {
    /// The glyph is built from the source letter's strokes with the tweaks.
    Composed,
    /// The glyph is drawn by hand and was left alone; --redraw replaces it.
    DrawnByHand,
}

/// The reply of `glyph compose-from-letter`: the op to apply (none when the
/// glyph is left alone) and an account of it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Composed {
    /// The op to execute: one undo step for the glyph (and its removal when
    /// it was added).
    #[serde(skip)]
    pub op: Option<Op>,
    /// The name the new glyph has in this font.
    pub glyph: String,
    /// The letter from which its strokes are copied.
    pub from: String,
    pub status: ComposeStatus,
    /// The glyph was not in the font and is added (with the source's
    /// advance) in the same change.
    #[serde(default)]
    pub added: bool,
    /// The font already had a glyph of that name; undo brings it back.
    #[serde(default)]
    pub replaced: bool,
    /// The tweaks applied, so the reply shows exactly what was asked.
    pub tweaks: ComposeTweaks,
    /// The next step, when the glyph was not built.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// Build `name` from `from`'s strokes with `tweaks`. The source must have
/// strokes to reuse. The glyph is added (with the source's advance) when
/// the font does not have it, and a glyph drawn by hand is left alone
/// unless `redraw`. The op is applied by the caller, as one undo step.
pub fn compose_from_letter(
    font: &Font,
    name: &str,
    from: &str,
    tweaks: ComposeTweaks,
    redraw: bool,
) -> Result<Composed> {
    validate_glyph_name(name)?;
    tweaks.validate()?;
    let _ = source_of(font, from)?;

    let existing = font.glyphs.get(name);
    if let Some(g) = existing
        && crate::han_compose::drawn_by_hand(g)
        && !redraw
    {
        return Ok(Composed {
            op: None,
            glyph: name.to_owned(),
            from: from.to_owned(),
            status: ComposeStatus::DrawnByHand,
            added: false,
            replaced: false,
            tweaks,
            hint: Some(format!(
                "`{name}` is drawn by hand and was left alone; pass --redraw to build it from `{from}` instead."
            )),
        });
    }
    let (added, replaced) = match existing {
        None => (true, false),
        Some(_) => (false, true),
    };

    Ok(Composed {
        op: Some(Op::ComposeFromLetter {
            glyph: name.to_owned(),
            from: from.to_owned(),
            tweaks,
        }),
        glyph: name.to_owned(),
        from: from.to_owned(),
        status: ComposeStatus::Composed,
        added,
        replaced,
        tweaks,
        hint: None,
    })
}

/// The source's strokes with every tweak applied. The strokes are not yet
/// validated as a whole (ids may still collide); the op applies them as
/// `SetStrokes` does.
pub(crate) fn tweaked_strokes(
    font: &Font,
    source: &Glyph,
    tweaks: &ComposeTweaks,
) -> Result<Vec<Stroke>> {
    let advance = source.advance;
    let mut strokes = source.strokes.clone();

    if tweaks.mirror {
        let affine = Affine::new([-1.0, 0.0, 0.0, 1.0, advance, 0.0]);
        for stroke in &mut strokes {
            let mut path = stroke.skeleton.to_bezpath()?;
            path.apply_affine(affine);
            stroke.skeleton = SvgPath::from_bezpath(&path);
        }
    }
    if tweaks.close_bowl {
        for stroke in &mut strokes {
            if stroke.role == StrokeRole::Bowl {
                close_bowl(stroke)?;
            }
        }
    }
    if tweaks.open_bowl {
        for stroke in &mut strokes {
            if stroke.role == StrokeRole::Bowl {
                open_bowl(stroke)?;
            }
        }
    }
    if let Some(amount) = tweaks.lengthen_tail {
        lengthen_tail(&mut strokes, amount)?;
    }
    if tweaks.add_bar {
        let y = tweaks.bar_at.unwrap_or(font.metrics.x_height);
        add_bar(&mut strokes, y)?;
    }
    Ok(strokes)
}

/// The two ends of an open path: its first move and the on-curve point it
/// last reaches. `None` for a closed path (nothing to open or lengthen).
fn open_ends(path: &BezPath) -> Option<(Point, Point)> {
    let els = path.elements();
    if els.iter().any(|e| matches!(e, PathEl::ClosePath)) {
        return None;
    }
    let start = match els.first()? {
        PathEl::MoveTo(p) => *p,
        _ => return None,
    };
    let end = els.iter().rev().find_map(|el| match el {
        PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => Some(*p),
        _ => None,
    })?;
    Some((start, end))
}

/// Close an open bowl with a straight line from its end back to its start.
fn close_bowl(stroke: &mut Stroke) -> Result<()> {
    let path = stroke.skeleton.to_bezpath()?;
    if matches!(path.elements().last(), Some(PathEl::ClosePath)) {
        return Ok(());
    }
    let Some((start, _)) = open_ends(&path) else {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "stroke `{}` has no open ends to close into a bowl",
                stroke.id
            ),
        )
        .with_hint("A bowl to close is an open stroke whose role is `bowl`."));
    };
    let mut path = path;
    path.line_to(start);
    path.close_path();
    stroke.skeleton = SvgPath::from_bezpath(&path);
    Ok(())
}

/// Open a closed bowl: drop the closing segment, and the straight closing
/// line `close_bowl` added, so `c` comes back out of a closed `o`.
fn open_bowl(stroke: &mut Stroke) -> Result<()> {
    let path = stroke.skeleton.to_bezpath()?;
    let els = path.elements();
    if !matches!(els.last(), Some(PathEl::ClosePath)) {
        return Ok(());
    }
    let Some(PathEl::MoveTo(start)) = els.first() else {
        return Ok(());
    };
    let mut els = els.to_vec();
    els.pop(); // the closing segment
    if let Some(PathEl::LineTo(p)) = els.last()
        && *p == *start
    {
        els.pop(); // the straight line `close_bowl` added
    }
    stroke.skeleton = SvgPath::from_bezpath(&BezPath::from_vec(els));
    Ok(())
}

/// Extend the deepest open end of the strokes straight down by `amount`.
fn lengthen_tail(strokes: &mut [Stroke], amount: f64) -> Result<()> {
    let mut best: Option<(usize, bool, Point)> = None; // (index, at_start, point)
    for (i, stroke) in strokes.iter().enumerate() {
        let path = stroke.skeleton.to_bezpath()?;
        let Some((start, end)) = open_ends(&path) else {
            continue;
        };
        for (at_start, p) in [(true, start), (false, end)] {
            if best.is_none_or(|(_, _, b)| p.y < b.y) {
                best = Some((i, at_start, p));
            }
        }
    }
    let Some((i, at_start, p)) = best else {
        return Err(Error::new(
            ErrorCode::Validation,
            "the source letter has no open stroke to lengthen",
        )
        .with_hint("Pass --lengthen-tail only for a letter with a tail, such as p, q or g."));
    };
    let lowered = Point::new(p.x, p.y - amount);
    let mut path = strokes[i].skeleton.to_bezpath()?;
    if at_start {
        let first = match path.elements().first() {
            Some(PathEl::MoveTo(p)) => *p,
            _ => p,
        };
        let mut els = path.elements().to_vec();
        els[0] = PathEl::MoveTo(lowered);
        els.insert(1, PathEl::LineTo(first));
        path = BezPath::from_vec(els);
    } else {
        path.line_to(lowered);
    }
    strokes[i].skeleton = SvgPath::from_bezpath(&path);
    Ok(())
}

/// Add a crossbar across the ink's own width, at height `y`.
fn add_bar(strokes: &mut Vec<Stroke>, y: f64) -> Result<()> {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    for stroke in strokes.iter() {
        let b = stroke.skeleton.to_bezpath()?.bounding_box();
        min_x = min_x.min(b.x0);
        max_x = max_x.max(b.x1);
    }
    if !min_x.is_finite() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the source letter has no ink to span a bar across",
        )
        .with_hint("Add --add-bar only to a letter with strokes."));
    }
    let mut bar = BezPath::new();
    bar.move_to(Point::new(min_x, y));
    bar.line_to(Point::new(max_x, y));
    strokes.push(Stroke {
        flourish: None,
        id: fresh_stroke_id(strokes, "bar"),
        role: StrokeRole::Crossbar,
        skeleton: SvgPath::from_bezpath(&bar),
        start: None,
        end: None,
        width: Default::default(),
    });
    Ok(())
}

/// A stroke id not already used: `bar`, else `bar2`, `bar3`, …
fn fresh_stroke_id(strokes: &[Stroke], base: &str) -> String {
    if !strokes.iter().any(|s| s.id == base) {
        return base.to_owned();
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base}{n}");
        if !strokes.iter().any(|s| s.id == candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// The source that the op is built from, or the reason why it cannot be.
/// The builder and the op share this check, so they refuse the same way.
pub(crate) fn source_of<'a>(font: &'a Font, from: &str) -> Result<&'a Glyph> {
    let source = font.glyphs.get(from).ok_or_else(|| {
        Error::new(
            ErrorCode::NotFound,
            format!("the font has no glyph `{from}` to build from"),
        )
        .with_detail("glyph", from)
        .with_hint("Run `glyph list` to see the letters this font draws, and pass one of them with --from.")
    })?;
    if source.strokes.is_empty() && source.shapes.is_empty() && source.components.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{from}` has no strokes to reuse"),
        )
        .with_detail("glyph", from)
        .with_hint(
            "Draw it first (`glyph set-skeleton`), or pick a letter the font already draws.",
        ));
    }
    Ok(source)
}
