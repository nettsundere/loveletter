//! `glyph flourish`: a decorative stroke added to a letter from a short
//! description, and taken off again.
//!
//! There are three kinds ([`FlourishKind`]):
//! - a canopy: a new stroke that curls at the left of a capital and sweeps
//!   over the letters that follow;
//! - an under-sweep: the turn of a descender (g, j, y) widened into a loop
//!   under the letter before it;
//! - a longer bar: a crossbar with free ends (t) that reaches a little past
//!   the letters beside it.
//!
//! Every size comes from the glyph's own skeleton and the font's lines, so
//! the same request draws the same flourish in any font. The skeletons are
//! upright (the font's slant is applied when the glyph is drawn), so a
//! flourish leans with its letter.
//!
//! A canopy is a stroke with the role `flourish`. In a joined font the pen
//! never enters or leaves a letter by such a stroke (see `cursive::drawing`),
//! so the canopy can stand anywhere among the strokes and the letter still
//! joins by the strokes that write it.
//!
//! Each stroke that a flourish added or reshaped keeps a record of it
//! ([`Stroke::flourish`]): the kind, the reach, and the skeleton that the
//! stroke had before. Taking the flourish off reads that record. Running
//! the same request twice therefore changes nothing the second time.

use kurbo::{BezPath, ParamCurveNearest, PathEl, Point, Rect, Shape, Vec2};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{
    Flourish, FlourishKind, Font, Glyph, Stroke, StrokeRole, SvgPath, Terminal, WidthProfile,
};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// The smallest and the largest reach that a flourish takes.
pub const REACHES: (f64, f64) = (0.25, 2.0);

/// The next step after a reach that is out of range.
pub const REACH_HINT: &str = "Give a factor between 0.25 and 2: 1 is the usual size, 0.5 reaches half as far, 1.5 half as far again. A flourish twice the usual size already crowds the words.";

/// The next step when no glyph was named.
pub const NO_GLYPH_HINT: &str = "Name the glyphs (`glyph flourish B K`), or pass `--all-capitals` to give every capital a canopy.";

const NOT_STROKES_HINT: &str = "Draw the glyph with strokes first: `glyph set-skeleton`, or `glyph fit-skeleton` for a baked outline.";
const FOLLOWS_HINT: &str = "Give the flourish to that letter. Every glyph that is built on the letter then takes the flourish too.";
const NO_TURN_HINT: &str = "An under-sweep fits a letter whose last stroke comes down a stem, turns left under the baseline and rises to its exit, as in g, j and y.";
const READS_AS_HINT: &str =
    "Leave this letter plain: the direction of its turn is what tells the two letters apart.";
const NO_BAR_HINT: &str =
    "A longer bar fits a letter whose crossbar touches no other stroke at its ends, as in t.";
const NO_KIND_HINT: &str =
    "Name the kind yourself: `--kind canopy` fits any glyph that is drawn with strokes.";

/// What to flourish, and how.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The glyphs, by name.
    pub glyphs: Vec<String>,
    /// Every capital letter that is drawn with strokes of its own, besides
    /// the glyphs named.
    pub all_capitals: bool,
    /// The kind of flourish. `None` gives each glyph the kind that fits it:
    /// a canopy for a capital, an under-sweep for a letter with a turn
    /// under the baseline, a longer bar for a letter with a free crossbar.
    pub kind: Option<FlourishKind>,
    /// How far the flourish reaches, as a factor of its usual size.
    pub reach: f64,
    /// Take the flourish off instead (every kind when `kind` is `None`).
    pub remove: bool,
}

impl Request {
    /// A flourish of the kind that fits, at the usual size, for one glyph.
    pub fn one(glyph: &str) -> Request {
        Request {
            glyphs: vec![glyph.to_owned()],
            all_capitals: false,
            kind: None,
            reach: 1.0,
            remove: false,
        }
    }
}

/// What `glyph flourish` did or would do: one batch, and so one undo step,
/// for every glyph that changes.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Flourished {
    /// The glyphs that were given a flourish, in the order asked.
    pub flourished: Vec<FlourishedGlyph>,
    /// The glyphs that a flourish was taken off.
    pub removed: Vec<FlourishedGlyph>,
    /// The glyphs that already were as asked.
    pub unchanged: Vec<String>,
    /// The glyphs that could not take the flourish, each with the reason.
    pub skipped: Vec<SkippedGlyph>,
    /// `None` when nothing changes.
    #[serde(skip)]
    pub op: Option<Op>,
}

/// One glyph and the flourish that it was given, or that was taken off it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FlourishedGlyph {
    pub glyph: String,
    pub kind: FlourishKind,
    /// The stroke that is the flourish (a canopy) or that carries it.
    pub stroke: String,
}

/// A glyph that could not take the flourish.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SkippedGlyph {
    pub glyph: String,
    /// A stable name of the reason: `not_drawn_with_strokes`,
    /// `follows_its_letter`, `no_turn_under_the_baseline`,
    /// `reads_as_another`, `no_free_bar` or `no_kind_fits`.
    pub code: String,
    /// The reason in words.
    pub reason: String,
    /// What to do next.
    pub hint: String,
}

/// Why a glyph cannot take a flourish.
enum Why {
    NotStrokes,
    Follows(String),
    JoinedForm(String),
    NoTurn,
    ReadsAs(String),
    NoBar,
    NoKind,
}

impl Why {
    fn skipped(self, glyph: &str) -> SkippedGlyph {
        let (code, reason, hint) = match self {
            Why::NotStrokes => (
                "not_drawn_with_strokes",
                format!("`{glyph}` is not drawn with strokes, so it has no stroke to flourish"),
                NOT_STROKES_HINT,
            ),
            Why::Follows(letter) => (
                "follows_its_letter",
                format!("`{glyph}` is built on `{letter}` and follows its drawing"),
                FOLLOWS_HINT,
            ),
            Why::JoinedForm(letter) => (
                "follows_its_letter",
                format!("`{glyph}` is a joined form, which `font join on` draws from `{letter}`"),
                FOLLOWS_HINT,
            ),
            Why::NoTurn => (
                "no_turn_under_the_baseline",
                format!("`{glyph}` has no turn under the baseline that an under-sweep could widen"),
                NO_TURN_HINT,
            ),
            Why::ReadsAs(other) => (
                "reads_as_another",
                format!(
                    "`{glyph}` turns to the right under the baseline; swept to the left it would read as `{other}`"
                ),
                READS_AS_HINT,
            ),
            Why::NoBar => (
                "no_free_bar",
                format!("`{glyph}` has no crossbar with free ends that could be made longer"),
                NO_BAR_HINT,
            ),
            Why::NoKind => (
                "no_kind_fits",
                format!(
                    "`{glyph}` is not a capital, and it has neither a turn under the baseline nor a crossbar with free ends"
                ),
                NO_KIND_HINT,
            ),
        };
        SkippedGlyph {
            glyph: glyph.to_owned(),
            code: code.to_owned(),
            reason,
            hint: hint.to_owned(),
        }
    }
}

/// Refuse a reach that is not a number between [`REACHES`].
pub fn validate_reach(reach: f64) -> Result<()> {
    if reach.is_finite() && (REACHES.0..=REACHES.1).contains(&reach) {
        return Ok(());
    }
    Err(Error::new(
        ErrorCode::Validation,
        format!(
            "the reach must be a factor between {} and {}",
            REACHES.0, REACHES.1
        ),
    )
    .with_detail("reach", reach)
    .with_hint(REACH_HINT))
}

/// Give the glyphs of `request` their flourish, or take it off (see the
/// module). Nothing is applied here: the result carries the batch to run.
pub fn flourish(font: &Font, request: &Request) -> Result<Flourished> {
    validate_reach(request.reach)?;
    let mut names: Vec<String> = Vec::new();
    for name in &request.glyphs {
        font.glyph(name)?;
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    if request.all_capitals {
        for g in font.ordered_glyphs() {
            if is_capital(g) && draws_itself(font, g).is_ok() && !names.contains(&g.name) {
                names.push(g.name.clone());
            }
        }
    }
    if names.is_empty() {
        return Err(
            Error::new(ErrorCode::Usage, "no glyph was named to flourish").with_hint(NO_GLYPH_HINT),
        );
    }
    let mut out = Flourished {
        flourished: Vec::new(),
        removed: Vec::new(),
        unchanged: Vec::new(),
        skipped: Vec::new(),
        op: None,
    };
    let mut ops = Vec::new();
    for name in &names {
        let glyph = font.glyph(name)?;
        let done = if request.remove {
            match draws_itself(font, glyph) {
                Ok(()) => Ok(removed(glyph, request.kind)?),
                Err(why) => Err(why),
            }
        } else {
            flourished(font, glyph, request)?
        };
        match done {
            Err(why) => out.skipped.push(why.skipped(name)),
            Ok((strokes, touched)) => {
                if same_strokes(&strokes, &glyph.strokes)? {
                    out.unchanged.push(name.clone());
                    continue;
                }
                let touched = touched.into_iter().map(|(kind, stroke)| FlourishedGlyph {
                    glyph: name.clone(),
                    kind,
                    stroke,
                });
                if request.remove {
                    out.removed.extend(touched);
                } else {
                    out.flourished.extend(touched);
                }
                ops.push(Op::SetStrokes {
                    glyph: name.clone(),
                    strokes,
                });
            }
        }
    }
    if !ops.is_empty() {
        let changed: Vec<&str> = ops
            .iter()
            .filter_map(|op| match op {
                Op::SetStrokes { glyph, .. } => Some(glyph.as_str()),
                _ => None,
            })
            .collect();
        let whom = if changed.len() <= 4 {
            changed.join(" ")
        } else {
            format!("{} glyphs", changed.len())
        };
        let label = if request.remove {
            format!("take the flourish off {whom}")
        } else {
            format!("flourish {whom}")
        };
        out.op = Some(Op::Batch {
            label: Some(label),
            ops,
        });
    }
    Ok(out)
}

/// The kind of flourish that [`flourish`] would give the glyph named `name`
/// when no kind is asked for. `None` for a glyph that takes none, and for
/// one that carries that flourish already. The apps offer Add Flourish for
/// a glyph that has a kind here.
pub fn offered_kind(font: &Font, name: &str) -> Option<FlourishKind> {
    let glyph = font.glyphs.get(name)?;
    let (strokes, touched) = flourished(font, glyph, &Request::one(name)).ok()?.ok()?;
    let changes = !same_strokes(&strokes, &glyph.strokes).ok()?;
    touched.first().map(|(kind, _)| *kind).filter(|_| changes)
}

/// Whether one of the glyph's strokes carries a flourish that
/// [`flourish`] can take off. The apps offer Remove Flourish for it.
pub fn has_flourish(font: &Font, name: &str) -> bool {
    font.glyphs
        .get(name)
        .is_some_and(|g| g.strokes.iter().any(|s| s.flourish.is_some()))
}

/// Whether the glyph is decorated: one of its strokes is a flourish, by its
/// role or by its record, or the glyph is built on a letter that is. Such
/// a glyph may reach past the font's lines, as a swash does.
pub(crate) fn is_flourished(font: &Font, glyph: &Glyph) -> bool {
    fn decorated(font: &Font, glyph: &Glyph, depth: usize) -> bool {
        glyph
            .strokes
            .iter()
            .any(|s| s.role == StrokeRole::Flourish || s.flourish.is_some())
            || (depth < 4
                && glyph.components.iter().any(|c| {
                    font.glyphs
                        .get(&c.base)
                        .is_some_and(|base| decorated(font, base, depth + 1))
                }))
    }
    decorated(font, glyph, 0)
}

/// The glyph as it is spaced: the plain letter, drawn again without the
/// strokes whose role is `flourish` and with every reshaped stroke as it
/// was. A flourish hangs over the letters beside its letter (a canopy over
/// the next ones, a longer bar past both neighbours), so it takes no room
/// of its own. `None` for a glyph with no flourish.
pub(crate) fn plain_letter(font: &Font, glyph: &Glyph) -> Result<Option<Glyph>> {
    if glyph.baked
        || !glyph
            .strokes
            .iter()
            .any(|s| s.role == StrokeRole::Flourish || s.flourish.is_some())
    {
        return Ok(None);
    }
    let mut plain = glyph.clone();
    plain.strokes = Vec::new();
    for s in &glyph.strokes {
        if s.role == StrokeRole::Flourish {
            continue;
        }
        plain
            .strokes
            .push(plain_stroke(s)?.unwrap_or_else(|| s.clone()));
    }
    plain.outline =
        crate::expand::expand_in(font, &plain, &crate::expand::ExpandOptions::default())?;
    Ok(Some(plain))
}

/// The stroke as it was before a flourish reshaped it, where it stands
/// now. `None` for a stroke that no flourish reshaped.
pub(crate) fn plain_stroke(stroke: &Stroke) -> Result<Option<Stroke>> {
    match &stroke.flourish {
        Some(record) => plain_of(stroke, record),
        None => Ok(None),
    }
}

fn is_capital(glyph: &Glyph) -> bool {
    glyph.unicodes.iter().any(|c| c.is_uppercase())
}

/// The glyph is drawn with strokes of its own; otherwise why it is not.
fn draws_itself(font: &Font, glyph: &Glyph) -> std::result::Result<(), Why> {
    if let Some((letter, _)) = crate::cursive::JoinForm::of_glyph(glyph) {
        return Err(Why::JoinedForm(letter.to_owned()));
    }
    if glyph.baked || glyph.strokes.is_empty() {
        let letter = glyph.components.iter().find(|c| {
            font.glyphs
                .get(&c.base)
                .is_some_and(|base| !base.is_mark() && !base.strokes.is_empty())
        });
        return Err(match letter {
            Some(c) if !glyph.baked => Why::Follows(c.base.clone()),
            _ => Why::NotStrokes,
        });
    }
    Ok(())
}

type Changed = (Vec<Stroke>, Vec<(FlourishKind, String)>);

/// The glyph's strokes without the flourishes of `kind` (of every kind for
/// `None`), and what was taken off.
fn removed(glyph: &Glyph, kind: Option<FlourishKind>) -> Result<Changed> {
    let mut strokes = Vec::new();
    let mut touched = Vec::new();
    for s in &glyph.strokes {
        match &s.flourish {
            Some(f) if kind.is_none_or(|k| k == f.kind) => {
                touched.push((f.kind, s.id.clone()));
                if let Some(plain) = plain_of(s, f)? {
                    strokes.push(plain);
                }
            }
            _ => strokes.push(s.clone()),
        }
    }
    Ok((strokes, touched))
}

/// The stroke as it was before its flourish, where the stroke stands now.
/// `None` for a stroke that the flourish added. A stroke may have moved
/// since: spacing slides a glyph, and in a joined font it also moves the
/// exit. So a bar moves by as much as its first point did, and an
/// under-sweep gives back the old turn between the stem and the exit as
/// they are now.
fn plain_of(stroke: &Stroke, record: &Flourish) -> Result<Option<Stroke>> {
    let Some(plain) = &record.plain else {
        return Ok(None);
    };
    let was = plain.to_bezpath()?;
    let now = stroke.skeleton.to_bezpath()?;
    let skeleton = match record.kind {
        FlourishKind::Undersweep => turn_put_back(&was, &now),
        _ => None,
    };
    let skeleton = match skeleton {
        Some(skeleton) => skeleton,
        None => {
            // Where the flourished stroke started when it was drawn.
            let then = match record.kind {
                FlourishKind::Bar => bar_path(&was, record.reach).and_then(|p| first_point(&p)),
                _ => first_point(&was),
            };
            // A difference under the grid is rounding, not a move.
            match (then, first_point(&now)) {
                (Some(then), Some(now)) if then.distance(now) > 0.2 => {
                    SvgPath::from_bezpath(&(kurbo::Affine::translate(now - then) * was))
                }
                _ => plain.clone(),
            }
        }
    };
    Ok(Some(Stroke {
        skeleton,
        flourish: None,
        ..stroke.clone()
    }))
}

/// The swept stroke `now` with the turn of `was` in place of its loop: the
/// last three segments of `was`, starting where the stem of `now` ends and
/// ending on the exit of `now`. `None` when the two are not written with
/// the same segments, and `was` itself is then the best that there is.
fn turn_put_back(was: &BezPath, now: &BezPath) -> Option<SvgPath> {
    let (was, now) = (was.elements(), now.elements());
    let n = now.len();
    if was.len() != n || n < 5 {
        return None;
    }
    let stem_was = was[n - 4].end_point()?;
    let stem = now[n - 4].end_point()?;
    let exit_was = was[n - 1].end_point()?;
    let exit = now[n - 1].end_point()?;
    let moved = stem - stem_was;
    let exit_moved = exit - (exit_was + moved);
    if moved.hypot() < 0.2 && exit_moved.hypot() < 0.2 {
        return None;
    }
    let mut els = now[..n - 3].to_vec();
    for (i, el) in was[n - 3..].iter().enumerate() {
        let PathEl::CurveTo(a, b, p) = *el else {
            return None;
        };
        els.push(if i == 2 {
            PathEl::CurveTo(a + moved, b + moved + exit_moved, exit)
        } else {
            PathEl::CurveTo(a + moved, b + moved, p + moved)
        });
    }
    Some(SvgPath::from_bezpath(&BezPath::from_vec(els)))
}

/// The glyph's strokes with the flourish of `request`, and the stroke that
/// carries it.
fn flourished(
    font: &Font,
    glyph: &Glyph,
    request: &Request,
) -> Result<std::result::Result<Changed, Why>> {
    if let Err(why) = draws_itself(font, glyph) {
        return Ok(Err(why));
    }
    let kinds: &[FlourishKind] = match request.kind {
        Some(FlourishKind::Canopy) => &[FlourishKind::Canopy],
        Some(FlourishKind::Undersweep) => &[FlourishKind::Undersweep],
        Some(FlourishKind::Bar) => &[FlourishKind::Bar],
        None if is_capital(glyph) => &[FlourishKind::Canopy],
        None => &[FlourishKind::Undersweep, FlourishKind::Bar],
    };
    let mut first_why = None;
    for &kind in kinds {
        // The flourish is drawn from the plain letter, so that a second run,
        // or a run with another reach, starts from the same drawing.
        let (plain, _) = removed(glyph, Some(kind))?;
        // An under-sweep is the exception: it keeps the stem and the exit of
        // the stroke as it stands, which spacing may have moved since.
        let swept = kind == FlourishKind::Undersweep
            && glyph.strokes.iter().any(|s| {
                s.flourish
                    .as_ref()
                    .is_some_and(|f| f.kind == FlourishKind::Undersweep)
            });
        let plain = if swept { glyph.strokes.clone() } else { plain };
        let drawn = match kind {
            FlourishKind::Canopy => Ok(canopy(font, plain, request.reach)?),
            FlourishKind::Undersweep => undersweep(font, glyph, plain, request.reach)?,
            FlourishKind::Bar => bar(font, glyph, plain, request.reach)?,
        };
        match drawn {
            Ok((strokes, id)) => return Ok(Ok((strokes, vec![(kind, id)]))),
            // A letter that would read as another says so, whatever else
            // does not fit it.
            Err(why @ Why::ReadsAs(_)) => return Ok(Err(why)),
            Err(why) => first_why = first_why.or(Some(why)),
        }
    }
    Ok(Err(match (request.kind, first_why) {
        (Some(_), Some(why)) => why,
        _ => Why::NoKind,
    }))
}

/// The canopy: a stroke of its own, after the others. It starts beside the
/// letter's left shoulder, curls up over the top, runs over the letter and
/// past its right side, and ends rising. An upstroke is a hairline under a
/// pointed pen, so the end stays light over the next letter.
///
/// The offsets are those of a capital 720 high and scale with the font's
/// cap height. `reach` scales how far the stroke runs past the right side.
fn canopy(font: &Font, mut strokes: Vec<Stroke>, reach: f64) -> Result<(Vec<Stroke>, String)> {
    // The letter is measured without its other flourishes, so that a canopy
    // is the same over a letter with an under-sweep and over one without.
    let mut ink: Option<Rect> = None;
    for s in strokes.iter().filter(|s| s.role != StrokeRole::Flourish) {
        let plain = match &s.flourish {
            Some(record) => plain_of(s, record)?,
            None => None,
        };
        let b = plain
            .as_ref()
            .unwrap_or(s)
            .skeleton
            .to_bezpath()?
            .bounding_box();
        ink = Some(ink.map_or(b, |all| all.union(b)));
    }
    let ink = ink.unwrap_or(Rect::new(0.0, 0.0, 0.0, font.metrics.cap_height));
    let k = font.metrics.cap_height / 720.0;
    let left = |dx: f64, dy: f64| Point::new(ink.x0 + dx * k, ink.y1 + dy * k);
    let right = |dx: f64, dy: f64| Point::new(ink.x1 + dx * k * reach, ink.y1 + dy * k);
    let mut path = BezPath::new();
    path.move_to(left(-60.0, -260.0));
    path.curve_to(left(-170.0, -170.0), left(-160.0, 30.0), left(10.0, 60.0));
    path.curve_to(left(200.0, 95.0), right(140.0, 60.0), right(330.0, 75.0));
    path.curve_to(right(420.0, 82.0), right(480.0, 110.0), right(520.0, 150.0));
    let mut id = "canopy".to_owned();
    let mut n = 1;
    while strokes.iter().any(|s| s.id == id) {
        n += 1;
        id = format!("canopy{n}");
    }
    strokes.push(Stroke {
        id: id.clone(),
        role: StrokeRole::Flourish,
        skeleton: SvgPath::from_bezpath(&on_grid(&path)),
        start: Some(Terminal::Round),
        end: Some(Terminal::Round),
        width: WidthProfile::Uniform,
        flourish: Some(Flourish {
            kind: FlourishKind::Canopy,
            reach,
            plain: None,
        }),
    });
    Ok((strokes, id))
}

/// The last stroke that writes the letter: not a dot and not a flourish.
fn last_written(font: &Font, glyph: &Glyph, strokes: &[Stroke]) -> Result<Option<usize>> {
    let pen = font.pen_of(glyph).width;
    for (i, s) in strokes.iter().enumerate().rev() {
        if s.role != StrokeRole::Flourish
            && !crate::cursive::is_dot(&s.skeleton.to_bezpath()?, pen, font.metrics.x_height)
        {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

/// How the last four segments of a stroke run under the baseline.
enum Turn {
    /// Down a stem, to the left at the bottom, and up to the exit.
    Left,
    /// The same, to the right at the bottom (q).
    Right,
}

/// The turn that `els` ends with, if its last four segments are a stem
/// that comes down below the baseline, a turn at the bottom, the way back
/// up, and the rise to the exit.
fn turn_of(els: &[PathEl], font: &Font, pen: f64) -> Option<Turn> {
    let n = els.len();
    if n < 5
        || !matches!(els[0], PathEl::MoveTo(_))
        || els[1..]
            .iter()
            .any(|e| matches!(e, PathEl::MoveTo(_) | PathEl::ClosePath))
        || !els[n - 4..]
            .iter()
            .all(|e| matches!(e, PathEl::CurveTo(..)))
    {
        return None;
    }
    let depth = -font.metrics.descender;
    let top = els[n - 5].end_point()?;
    let stem = els[n - 4].end_point()?;
    let bottom = els[n - 3].end_point()?;
    let back = els[n - 2].end_point()?;
    let exit = els[n - 1].end_point()?;
    let comes_down = top.y > 0.0 && stem.y < -0.25 * depth && (stem.x - top.x).abs() <= pen;
    let rises = bottom.y < stem.y && back.y > bottom.y && exit.y > back.y && exit.y > stem.y;
    if !(comes_down && rises) {
        return None;
    }
    if bottom.x < stem.x && exit.x > bottom.x {
        Some(Turn::Left)
    } else if bottom.x > stem.x {
        Some(Turn::Right)
    } else {
        None
    }
}

/// The under-sweep: the last three segments of the letter's last stroke
/// (the turn at the bottom, the way back up, the rise to the exit) drawn as
/// a wide loop under the letter before. The stem and the exit stay where
/// they are, so the letter joins as it did.
///
/// The heights are fractions of the font's descender, and the widths those
/// of a letter with an x-height of 350, scaled with the font's. `reach`
/// scales the widths.
fn undersweep(
    font: &Font,
    glyph: &Glyph,
    mut strokes: Vec<Stroke>,
    reach: f64,
) -> Result<std::result::Result<(Vec<Stroke>, String), Why>> {
    let Some(i) = last_written(font, glyph, &strokes)? else {
        return Ok(Err(Why::NoTurn));
    };
    let pen = font.pen_of(glyph).width;
    let path = strokes[i].skeleton.to_bezpath()?;
    let els = path.elements();
    match turn_of(els, font, pen) {
        Some(Turn::Left) => {}
        Some(Turn::Right) => {
            return Ok(Err(match twin_turning_left(font, glyph, els)? {
                Some(other) => Why::ReadsAs(other),
                None => Why::NoTurn,
            }));
        }
        None => return Ok(Err(Why::NoTurn)),
    }
    let n = els.len();
    let (Some(stem), Some(exit)) = (els[n - 4].end_point(), els[n - 1].end_point()) else {
        return Ok(Err(Why::NoTurn));
    };
    let depth = -font.metrics.descender;
    let w = font.metrics.x_height / 350.0 * reach;
    let at = |dx: f64, y: f64| snap(Point::new(stem.x - dx * w, -y * depth));
    let mut swept = BezPath::from_vec(els[..n - 3].to_vec());
    // The stem keeps going down a little before it turns.
    let down = snap(Point::new(
        stem.x,
        (-0.714 * depth).min(stem.y - 0.1 * depth),
    ));
    swept.curve_to(down, at(40.0, 0.95), at(170.0, 0.936));
    swept.curve_to(at(300.0, 0.921), at(350.0, 0.696), at(300.0, 0.536));
    swept.curve_to(at(240.0, 0.339), at(30.0, 0.286), exit);
    let stroke = &mut strokes[i];
    // A stroke that is swept already keeps the skeleton that it had before.
    let plain = match stroke.flourish.take() {
        Some(Flourish {
            kind: FlourishKind::Undersweep,
            plain: Some(plain),
            ..
        }) => plain,
        _ => stroke.skeleton.clone(),
    };
    stroke.flourish = Some(Flourish {
        kind: FlourishKind::Undersweep,
        reach,
        plain: Some(plain),
    });
    stroke.skeleton = SvgPath::from_bezpath(&swept);
    let id = stroke.id.clone();
    // In a joined font the stroke arrives at its exit along the direction
    // of the join, as spacing leaves it. A later `font space` then finds
    // the stroke as it wants it, and a second run draws the same stroke.
    let mut swept_letter = glyph.clone();
    swept_letter.strokes = strokes;
    if let Some(plugged) = crate::cursive::respaced_by_joins(font, &swept_letter, None, None)? {
        swept_letter.strokes[i].skeleton = plugged.strokes[i].skeleton.clone();
    }
    let strokes = swept_letter.strokes;
    Ok(Ok((strokes, id)))
}

/// Another letter of the font that is written like `glyph` up to the turn
/// under the baseline, and turns left there (g for q). With its turn swept
/// to the left, `glyph` would be drawn as that letter is.
fn twin_turning_left(font: &Font, glyph: &Glyph, els: &[PathEl]) -> Result<Option<String>> {
    let body = body_before_the_turn(els);
    for other in font.ordered_glyphs() {
        if other.name == glyph.name || other.unicodes.is_empty() || other.baked {
            continue;
        }
        let Some(i) = last_written(font, other, &other.strokes)? else {
            continue;
        };
        let path = match &other.strokes[i].flourish {
            Some(Flourish {
                plain: Some(plain), ..
            }) => plain.to_bezpath()?,
            _ => other.strokes[i].skeleton.to_bezpath()?,
        };
        let theirs = path.elements();
        if matches!(
            turn_of(theirs, font, font.pen_of(other).width),
            Some(Turn::Left)
        ) && same_points(&body, &body_before_the_turn(theirs))
        {
            return Ok(Some(other.name.clone()));
        }
    }
    Ok(None)
}

/// The points of a stroke before its last four segments, measured from its
/// first point, so that two letters compare wherever they stand.
fn body_before_the_turn(els: &[PathEl]) -> Vec<Point> {
    let Some(PathEl::MoveTo(origin)) = els.first().copied() else {
        return Vec::new();
    };
    els[..els.len().saturating_sub(4)]
        .iter()
        .flat_map(points_of)
        .map(|p| (p - origin).to_point())
        .collect()
}

fn points_of(el: &PathEl) -> Vec<Point> {
    match *el {
        PathEl::MoveTo(p) | PathEl::LineTo(p) => vec![p],
        PathEl::QuadTo(a, p) => vec![a, p],
        PathEl::CurveTo(a, b, p) => vec![a, b, p],
        PathEl::ClosePath => Vec::new(),
    }
}

fn same_points(a: &[Point], b: &[Point]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.distance(*q) < 1.0)
}

/// The longer bar: the letter's crossbar with free ends, drawn as one
/// curve that starts before the old bar and a little under it, and ends
/// past it and a little over it, with a slight wave between. The lengths
/// are fractions of the bar's own length, which `reach` scales.
fn bar(
    font: &Font,
    glyph: &Glyph,
    mut strokes: Vec<Stroke>,
    reach: f64,
) -> Result<std::result::Result<(Vec<Stroke>, String), Why>> {
    let pen = font.pen_of(glyph).width;
    let paths: Vec<BezPath> = strokes
        .iter()
        .map(|s| s.skeleton.to_bezpath())
        .collect::<Result<_>>()?;
    let free = |i: usize, end: Point| {
        paths.iter().enumerate().all(|(j, other)| {
            j == i
                || strokes[j].role == StrokeRole::Flourish
                || other
                    .segments()
                    .all(|seg| seg.nearest(end, 0.5).distance_sq.sqrt() > 0.75 * pen)
        })
    };
    let found = strokes.iter().enumerate().find_map(|(i, s)| {
        if s.role != StrokeRole::Crossbar {
            return None;
        }
        let (start, end) = ends_of(&paths[i])?;
        let longer = bar_path(&paths[i], reach)?;
        (free(i, start) && free(i, end)).then_some((i, longer))
    });
    let Some((i, longer)) = found else {
        return Ok(Err(Why::NoBar));
    };
    let stroke = &mut strokes[i];
    stroke.flourish = Some(Flourish {
        kind: FlourishKind::Bar,
        reach,
        plain: Some(stroke.skeleton.clone()),
    });
    stroke.skeleton = SvgPath::from_bezpath(&on_grid(&longer));
    let id = stroke.id.clone();
    Ok(Ok((strokes, id)))
}

/// The bar `plain` made longer (see [`bar`]). `None` for a path that is
/// not one open piece with a length.
fn bar_path(plain: &BezPath, reach: f64) -> Option<BezPath> {
    let (start, end) = ends_of(plain)?;
    let length = start.distance(end);
    if length < 1.0 {
        return None;
    }
    // Left to right, whichever way the bar was drawn.
    let (from, to) = if start.x <= end.x {
        (start, end)
    } else {
        (end, start)
    };
    let along = (to - from) / length;
    let up = Vec2::new(-along.y, along.x);
    let from = from - along * (0.36 * reach * length) - up * (0.09 * reach * length);
    let to = to + along * (0.46 * reach * length) + up * (0.09 * reach * length);
    let chord = to - from;
    let wave = chord.hypot();
    let mut path = BezPath::new();
    path.move_to(from);
    path.curve_to(
        from + chord * 0.27 + up * (0.037 * wave),
        from + chord * 0.63 - up * (0.077 * wave),
        to,
    );
    Some(path)
}

/// The two ends of a path of one open piece.
fn ends_of(path: &BezPath) -> Option<(Point, Point)> {
    let els = path.elements();
    let PathEl::MoveTo(start) = *els.first()? else {
        return None;
    };
    if els[1..]
        .iter()
        .any(|e| matches!(e, PathEl::MoveTo(_) | PathEl::ClosePath))
    {
        return None;
    }
    Some((start, els.last()?.end_point()?))
}

fn first_point(path: &BezPath) -> Option<Point> {
    match path.elements().first() {
        Some(PathEl::MoveTo(p)) => Some(*p),
        _ => None,
    }
}

/// The point on a tenth of a unit.
fn snap(p: Point) -> Point {
    Point::new((p.x * 10.0).round() / 10.0, (p.y * 10.0).round() / 10.0)
}

/// The path with every coordinate on a tenth of a unit, as a skeleton is
/// stored. A second run then draws the same numbers as the first.
fn on_grid(path: &BezPath) -> BezPath {
    BezPath::from_vec(
        path.elements()
            .iter()
            .map(|el| match *el {
                PathEl::MoveTo(p) => PathEl::MoveTo(snap(p)),
                PathEl::LineTo(p) => PathEl::LineTo(snap(p)),
                PathEl::QuadTo(a, p) => PathEl::QuadTo(snap(a), snap(p)),
                PathEl::CurveTo(a, b, p) => PathEl::CurveTo(snap(a), snap(b), snap(p)),
                PathEl::ClosePath => PathEl::ClosePath,
            })
            .collect(),
    )
}

/// Whether two lists of strokes draw the same: the same strokes with the
/// same records, and skeletons that differ by no more than the grid.
fn same_strokes(a: &[Stroke], b: &[Stroke]) -> Result<bool> {
    if a.len() != b.len() {
        return Ok(false);
    }
    for (s, t) in a.iter().zip(b) {
        let same_record = match (&s.flourish, &t.flourish) {
            (None, None) => true,
            (Some(f), Some(g)) => f.kind == g.kind && (f.reach - g.reach).abs() < 1e-9,
            _ => false,
        };
        if !(same_record
            && s.id == t.id
            && s.role == t.role
            && s.start == t.start
            && s.end == t.end
            && s.width == t.width)
        {
            return Ok(false);
        }
        let (p, q) = (s.skeleton.to_bezpath()?, t.skeleton.to_bezpath()?);
        let (p, q): (Vec<Point>, Vec<Point>) = (
            p.elements().iter().flat_map(points_of).collect(),
            q.elements().iter().flat_map(points_of).collect(),
        );
        if p.len() != q.len() || p.iter().zip(&q).any(|(p, q)| p.distance(*q) > 0.15) {
            return Ok(false);
        }
    }
    Ok(true)
}
